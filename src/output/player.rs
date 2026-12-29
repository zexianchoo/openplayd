//! Shows mirrored H.264 or decoded pictures in an `ffplay` window and plays sound
//! with a second `ffplay`, one of each at a time. Writes only queue, so a stalled
//! player cannot block teardown.
use crate::{
    media::eld,
    output::video::{Profile, Route},
};
use std::{
    ffi::{OsStr, OsString},
    io::{self, Read, Write},
    process::{Child, Command, Stdio},
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicUsize, Ordering},
        mpsc::{self, Sender},
    },
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};

/// Video waiting for the player. Dropping part of a stream would corrupt it,
/// so more than this ends the session.
const QUEUE_LIMIT: usize = 32 * 1024 * 1024;

/// Sound waiting for the player, about 370 ms. Later sound is dropped until there
/// is room, so a stall cannot build up a growing delay.
const SOUND_LIMIT: usize = 64 * 1024;

/// Raw H.264 has no timestamps, and `ffplay` draws nothing without them. Frames
/// 1 ms apart are always due, so each is drawn as soon as it is decoded, and
/// `-framedrop` skips to the newest one after a stall. `-autoexit` closes the
/// window if this process dies without cleaning up.
const ARGS: &str = "-hide_banner -loglevel quiet -autoexit -flags low_delay -probesize 32 \
                    -analyzeduration 0 -framerate 60 -sync video -framedrop \
                    -vf setpts=N/1000/TB -x 960 -y 540 -window_title openplayd -f h264 -i -";

/// As [`ARGS`] for decoded pictures, after their size. Each is written when it is
/// due, so it is also drawn at once.
#[cfg(feature = "direct")]
const PICTURE_ARGS: &str = "-hide_banner -loglevel quiet -autoexit -probesize 32 -analyzeduration 0 \
                            -framerate 60 -sync video -framedrop -vf setpts=N/1000/TB -x 960 -y 540 \
                            -window_title openplayd -f rawvideo -pixel_format yuv420p -i -";

/// Decoded pictures waiting for the player. With more, writes are refused, so the
/// video waits for a stalled window instead of running on behind it.
#[cfg(feature = "direct")]
const PICTURE_LIMIT: usize = 2;

/// Skips the 44-byte WAV header and names its format instead. FFmpeg's WAV reader
/// holds back the first 64 KiB, which would delay all sound by about 260 ms.
/// The format is fully specified. Probing with `nobuffer` discarded the first
/// 4096 stereo frames on FFmpeg 8.0. `-ch_layout` needs FFmpeg 5.1.
const SOUND_ARGS: &str = "-hide_banner -loglevel quiet -autoexit -nodisp -nofind_stream_info \
                          -f s16le -sample_rate 44100 -ch_layout stereo \
                          -skip_initial_bytes 44 -i -";

/// `ffplay` has no option for the output device. SDL, which it plays through,
/// reads the name from here and fails if no device has it.
const DEVICE_VARIABLE: &str = "SDL_AUDIO_DEVICE_NAME";

/// What `ffplay` reports when it cannot open a sound output. It still exits with 0.
const NO_OUTPUT: &str = "audio open failed";

/// A name that no device should have.
const NO_DEVICE: &str = "openplayd check: no such device";

/// Longest wait for a player that is checking a sound output.
const CHECK_LIMIT: Duration = Duration::from_secs(10);

/// More errors than this fail the check.
const ERROR_LIMIT: usize = 64 * 1024;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Media {
    Video,
    Sound,
    #[cfg(feature = "direct")]
    Pictures {
        width: u32,
        height: u32,
    },
}

/// A player program that has been found to run.
pub struct Player {
    program: OsString,
    profile: Option<Profile>,
    media: Media,
    /// The sound output. `None` is the system's default.
    device: Option<OsString>,
    busy: Arc<AtomicBool>,
}

impl Player {
    /// Fails unless `program` runs, so a missing player stops startup.
    pub fn find(program: impl Into<OsString>) -> io::Result<Self> {
        let program = program.into();
        let status = Command::new(&program)
            .arg("-version")
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()?;
        if !status.success() {
            return Err(io::ErrorKind::Unsupported.into());
        }
        Ok(Self {
            program,
            profile: None,
            media: Media::Video,
            device: None,
            busy: Arc::default(),
        })
    }

    /// The same program for decoded yuv420p pictures, one in each write.
    #[cfg(feature = "direct")]
    pub fn for_pictures(&self, picture: crate::direct::Picture) -> Self {
        Self {
            program: self.program.clone(),
            profile: None,
            media: Media::Pictures {
                width: picture.width,
                height: picture.height,
            },
            device: None,
            busy: Arc::default(),
        }
    }

    /// The same program for the PCM of [`eld`], on the output called `device` or
    /// the system's default.
    pub fn for_sound(&self, device: Option<OsString>) -> Self {
        Self {
            program: self.program.clone(),
            profile: None,
            media: Media::Sound,
            device,
            busy: Arc::default(),
        }
    }

    /// Plays a moment of silence, and fails if the sound output does not open.
    /// The error is `NotFound` if the player reports that, `Unsupported` if it
    /// ignores the chosen device, and another kind if the check itself fails.
    pub fn check_sound(&self) -> io::Result<()> {
        if self.device.is_some() && self.opens(Some(NO_DEVICE.as_ref()), CHECK_LIMIT)? {
            return Err(io::ErrorKind::Unsupported.into());
        }
        match self.opens(self.device.as_deref(), CHECK_LIMIT)? {
            true => Ok(()),
            false => Err(io::ErrorKind::NotFound.into()),
        }
    }

    fn opens(&self, device: Option<&OsStr>, limit: Duration) -> io::Result<bool> {
        // Exercise the same input options as playback, but report device errors.
        let args = SOUND_ARGS.replace("-loglevel quiet", "-loglevel error");
        let mut child = self.command(&args, device).stderr(Stdio::piped()).spawn()?;
        // Small enough for any pipe, so a player that never reads cannot block this.
        let mut clip = [0; 4000];
        clip[..44].copy_from_slice(&wav_header());
        if let Some(mut pipe) = child.stdin.take() {
            // A player that fails early closes the pipe. Its message says why.
            let _ = pipe.write_all(&clip);
        }
        let end = Instant::now() + limit;
        // Read apart from the wait, because a wrapper can exit and leave a process
        // that keeps this open.
        let (sender, report) = mpsc::channel();
        if let Some(stderr) = child.stderr.take() {
            thread::Builder::new().spawn(move || {
                let mut errors = Vec::new();
                let read = stderr.take(ERROR_LIMIT as u64).read_to_end(&mut errors);
                let _ = sender.send(read.map(|_| errors));
            })?;
        }
        let status = loop {
            match child.try_wait() {
                Ok(Some(status)) => break status,
                Ok(None) if Instant::now() < end => thread::sleep(Duration::from_millis(10)),
                result => {
                    let _ = child.kill();
                    let _ = child.wait();
                    return Err(result.err().unwrap_or(io::ErrorKind::TimedOut.into()));
                }
            }
        };
        let errors = report
            .recv_timeout(end.saturating_duration_since(Instant::now()))
            .map_err(|_| io::ErrorKind::TimedOut)??;
        if errors.len() == ERROR_LIMIT {
            return Err(io::ErrorKind::InvalidData.into());
        }
        if String::from_utf8_lossy(&errors).contains(NO_OUTPUT) {
            return Ok(false);
        }
        match status.success() {
            true => Ok(true),
            false => Err(io::ErrorKind::Other.into()),
        }
    }

    fn command(&self, args: &str, device: Option<&OsStr>) -> Command {
        let mut command = Command::new(&self.program);
        command
            .args(args.split_ascii_whitespace())
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        // One set for this process would silently replace the default output.
        match device {
            Some(name) => command.env(DEVICE_VARIABLE, name),
            None => command.env_remove(DEVICE_VARIABLE),
        };
        command
    }

    /// Verify the executable's advertised software components without opening
    /// a display. A listing is not proof a frame has been presented.
    pub fn check_video(
        &self,
        profile: Profile,
    ) -> Result<(), crate::output::video::renderer::Stage> {
        use crate::output::video::renderer::{Decoder, Stage};
        let target = profile.target();
        if (target.decoder == Decoder::Software || profile.route() == Route::Mirror)
            && !self.lists("-decoders", &["h264"])
        {
            return Err(Stage::Decoder);
        }
        let mut filters = vec!["scale", "format", "setsar"];
        if target.color.bt709 {
            filters.push("setparams");
        }
        if target.transform.horizontal
            || target.transform.rotation == crate::output::video::Rotation::HalfTurn
        {
            filters.push("hflip");
        }
        if target.transform.vertical
            || target.transform.rotation == crate::output::video::Rotation::HalfTurn
        {
            filters.push("vflip");
        }
        if matches!(
            target.transform.rotation,
            crate::output::video::Rotation::Clockwise
                | crate::output::video::Rotation::CounterClockwise
        ) {
            filters.push("transpose");
        }
        filters.push(if target.transform.crop { "crop" } else { "pad" });
        if profile.route() == Route::Direct {
            filters.push("fps");
            if target.delay_ms > 0 {
                filters.push("adelay");
            }
            if target.delay_ms < 0 {
                filters.extend(["atrim", "asetpts"]);
            }
        }
        if !self.lists("-filters", &filters) {
            return Err(Stage::Converter);
        }
        Ok(())
    }

    /// The direct decoder handles geometry. Check the separate raw-picture
    /// player for the requested presentation filters too.
    #[cfg(feature = "direct")]
    pub fn check_picture_player(
        &self,
        profile: Profile,
    ) -> Result<(), crate::output::video::renderer::Stage> {
        use crate::output::video::renderer::{Rgb, Stage};
        let color = profile.target().color;
        let mut filters = vec!["setpts"];
        if color.bt709 {
            filters.push("setparams");
        }
        if color.rgb == Rgb::Full {
            filters.extend(["scale", "format"]);
        }
        if !self.lists("-filters", &filters) {
            return Err(Stage::Converter);
        }
        Ok(())
    }

    fn lists(&self, option: &str, names: &[&str]) -> bool {
        const LIMIT: u64 = 256 * 1024;
        let Ok(mut child) = Command::new(&self.program)
            .args(["-hide_banner", option])
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
        else {
            return false;
        };
        let pipe = child.stdout.take();
        let (send, receive) = mpsc::sync_channel(1);
        let reader = thread::Builder::new().spawn(move || {
            let mut bytes = Vec::new();
            if let Some(pipe) = pipe
                && pipe.take(LIMIT).read_to_end(&mut bytes).is_ok()
            {
                let _ = send.send(bytes);
            }
        });
        let end = Instant::now() + CHECK_LIMIT;
        let success = loop {
            match child.try_wait() {
                Ok(Some(status)) => break status.success(),
                Ok(None) if reader.is_ok() && Instant::now() < end => {
                    thread::sleep(Duration::from_millis(10))
                }
                _ => {
                    let _ = child.kill();
                    let _ = child.wait();
                    break false;
                }
            }
        };
        if !success {
            return false;
        }
        let Ok(bytes) = receive.recv_timeout(end.saturating_duration_since(Instant::now())) else {
            return false;
        };
        if bytes.len() >= LIMIT as usize {
            return false;
        }
        let text = String::from_utf8_lossy(&bytes);
        names.iter().all(|&name| {
            text.lines()
                .any(|line| line.split_ascii_whitespace().nth(1) == Some(name))
        })
    }

    /// Configure video only. Raw pictures have already been transformed by the decoder.
    pub fn with_profile(mut self, profile: Profile) -> io::Result<Self> {
        // Validate the existing selection, never negotiate another fallback
        // after the receiver has committed to its mirror description.
        let mut selected = profile.target();
        selected.refresh_hz = profile.selected_hz();
        selected
            .resolve(profile.route(), crate::output::video::Capabilities::PLAYER)
            .map_err(|_| io::ErrorKind::Unsupported)?;
        match (self.media, profile.route()) {
            (Media::Video, Route::Mirror) => (),
            #[cfg(feature = "direct")]
            (Media::Pictures { width, height }, Route::Direct)
                if (width, height) == (profile.target().width, profile.target().height) => {}
            _ => return Err(io::ErrorKind::InvalidInput.into()),
        }
        self.profile = Some(profile);
        Ok(self)
    }

    /// Starts the program. Fails while another one from this player is open.
    pub fn open(&self) -> io::Result<Window> {
        if self.busy.swap(true, Ordering::SeqCst) {
            return Err(io::ErrorKind::ResourceBusy.into());
        }
        let claim = Arc::new(Claim(self.busy.clone()));
        let args = match self.media {
            Media::Video => ARGS,
            Media::Sound => SOUND_ARGS,
            #[cfg(feature = "direct")]
            Media::Pictures { width, height } => {
                &format!("-video_size {width}x{height} {PICTURE_ARGS}")
            }
        };
        let configured;
        let args = if let Some(profile) = self.profile {
            configured = video_args(args, profile);
            &configured
        } else {
            args
        };
        let mut child = self.command(args, self.device.as_deref()).spawn()?;
        let pipe = child.stdin.take();
        let mut window = Window {
            child,
            queue: None,
            queued: Arc::default(),
            closed: Arc::default(),
            media: self.media,
            worker: None,
            _claim: claim.clone(),
        };
        let mut pipe = pipe.ok_or(io::ErrorKind::BrokenPipe)?;
        let (queue, chunks) = mpsc::channel::<Vec<u8>>();
        let queued = window.queued.clone();
        let closed = window.closed.clone();
        window.worker = Some(thread::Builder::new().spawn(move || {
            let _claim = claim;
            // Ending drops the receiver, which fails the next write.
            for chunk in chunks {
                if closed.load(Ordering::SeqCst) || pipe.write_all(&chunk).is_err() {
                    return;
                }
                queued.fetch_sub(chunk.len(), Ordering::SeqCst);
            }
        })?);
        window.queue = Some(queue);
        if self.media == Media::Sound {
            window.write_all(&wav_header())?;
        }
        Ok(window)
    }
}

fn video_args(args: &str, profile: Profile) -> String {
    let target = profile.target();
    let args = args.replace(
        "-x 960 -y 540",
        &format!("-x {} -y {}", target.width, target.height),
    );
    let mut filters = String::new();
    let mut args = args;
    if target.fullscreen {
        args.insert_str(0, "-fs ");
    }
    if profile.route() == Route::Mirror {
        filters.push_str(&profile.geometry());
        filters.push(',');
        if target.decoder == crate::output::video::renderer::Decoder::Software {
            args.insert_str(0, "-vcodec h264 ");
        }
    }
    filters.push_str(profile.color_filter());
    args.replace("-vf setpts", &format!("-vf {filters}setpts"))
}

/// A WAV header for a stream of unknown length.
fn wav_header() -> [u8; 44] {
    let frame = eld::CHANNELS * 2;
    let mut header = *b"RIFF\xff\xff\xff\xffWAVEfmt \x10\0\0\0\x01\0........\
                       ....\x10\0data\xff\xff\xff\xff";
    header[22..24].copy_from_slice(&eld::CHANNELS.to_le_bytes());
    header[24..28].copy_from_slice(&eld::RATE.to_le_bytes());
    header[28..32].copy_from_slice(&(eld::RATE * u32::from(frame)).to_le_bytes());
    header[32..34].copy_from_slice(&frame.to_le_bytes());
    header
}

struct Claim(Arc<AtomicBool>);

impl Drop for Claim {
    fn drop(&mut self) {
        self.0.store(false, Ordering::SeqCst);
    }
}

/// Dropping this stops the player and discards what is queued.
pub struct Window {
    child: Child,
    queue: Option<Sender<Vec<u8>>>,
    queued: Arc<AtomicUsize>,
    closed: Arc<AtomicBool>,
    media: Media,
    worker: Option<JoinHandle<()>>,
    /// Shared with the worker. Another window cannot open until both are done.
    _claim: Arc<Claim>,
}

#[cfg(feature = "discovery")]
impl Window {
    /// Standalone lossless audio treats a full queue as failure. Only this
    /// writer can add bytes, so the worker can only make more space here.
    pub(crate) fn write_lossless(&mut self, bytes: &[u8]) -> io::Result<()> {
        self.flush()?;
        if self
            .queued
            .load(Ordering::SeqCst)
            .saturating_add(bytes.len())
            > SOUND_LIMIT
        {
            return Err(io::ErrorKind::WouldBlock.into());
        }
        self.write_all(bytes)
    }
}

impl Write for Window {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        // This is the only place that adds, so the limit cannot be overrun.
        let queued = self.queued.load(Ordering::SeqCst) + bytes.len();
        match self.media {
            Media::Video if queued > QUEUE_LIMIT => return Err(io::ErrorKind::TimedOut.into()),
            Media::Sound if queued > SOUND_LIMIT => {
                // The worker ends when the player does, and then nothing drains.
                if self.worker.as_ref().is_none_or(|w| w.is_finished()) {
                    return Err(io::ErrorKind::BrokenPipe.into());
                }
                // Each write is whole samples, so dropping one keeps the rest aligned.
                return Ok(bytes.len());
            }
            // A player that has exited is noticed by `flush`.
            #[cfg(feature = "direct")]
            Media::Pictures { .. } if queued > PICTURE_LIMIT * bytes.len() => {
                return Err(io::ErrorKind::WouldBlock.into());
            }
            _ => {}
        }
        self.queued.fetch_add(bytes.len(), Ordering::SeqCst);
        self.queue
            .as_ref()
            .and_then(|queue| queue.send(bytes.to_vec()).ok())
            .ok_or(io::ErrorKind::BrokenPipe)?;
        Ok(bytes.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        // Between writes, this is how a closed window is noticed.
        match self.child.try_wait()? {
            Some(_) => Err(io::ErrorKind::BrokenPipe.into()),
            None => Ok(()),
        }
    }
}

impl Drop for Window {
    fn drop(&mut self) {
        self.closed.store(true, Ordering::SeqCst);
        self.queue = None;
        // Killing the player also fails a pipe write the worker is stuck in.
        let _ = self.child.kill();
        let _ = self.child.wait();
        // If the program was a wrapper, the real player can still hold the pipe.
        // Leave the worker to end with it instead of blocking teardown.
        let Some(worker) = self.worker.take() else {
            return;
        };
        let end = Instant::now() + Duration::from_secs(1);
        while !worker.is_finished() && Instant::now() < end {
            thread::sleep(Duration::from_millis(5));
        }
        if worker.is_finished() {
            let _ = worker.join();
        }
    }
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use std::{fs, os::unix::fs::PermissionsExt, path::PathBuf};

    /// A stand-in that passes the version check, then runs `body`.
    struct Script(PathBuf);
    impl Script {
        fn new(name: &str, body: &str) -> Self {
            let file = format!("openplayd-player-{}-{name}", std::process::id());
            let path = std::env::temp_dir().join(file);
            let text = format!("#!/bin/sh\n[ \"$1\" = -version ] && exit 0\n{body}\n");
            fs::write(&path, text).unwrap();
            fs::set_permissions(&path, fs::Permissions::from_mode(0o700)).unwrap();
            Self(path)
        }

        /// On Linux, a process that another test is starting can briefly hold the
        /// new script open for writing, and running it then fails.
        fn player(&self) -> Player {
            let end = Instant::now() + Duration::from_secs(10);
            loop {
                match Player::find(&self.0) {
                    Err(e) if e.kind() == io::ErrorKind::ExecutableFileBusy => {
                        assert!(Instant::now() < end, "the script stayed busy");
                        thread::sleep(Duration::from_millis(10));
                    }
                    player => return player.unwrap(),
                }
            }
        }
    }
    impl Drop for Script {
        fn drop(&mut self) {
            let _ = fs::remove_file(&self.0);
        }
    }

    #[test]
    fn high_refresh_player_checks_selected_target_without_changing_frame_arguments() {
        use crate::output::video::Capabilities;
        let mut target = Profile::MIRROR.target();
        target.refresh_hz = 240;
        let software = target
            .resolve_display(Route::Mirror, Capabilities::PLAYER, &[60])
            .unwrap();
        let other = target
            .resolve(
                Route::Mirror,
                Capabilities {
                    refresh_hz: 240,
                    ..Capabilities::PLAYER
                },
            )
            .unwrap();
        let stub = Script::new("no-display", "exit 0");
        assert!(stub.player().with_profile(software).is_ok());
        assert!(stub.player().with_profile(other).is_err());
        assert_eq!(
            video_args(ARGS, software),
            video_args(ARGS, Profile::MIRROR)
        );
    }

    #[test]
    fn profile_window_flags_do_not_apply_to_sound_or_overscan() {
        use crate::output::video::Capabilities;
        let mut target = Profile::MIRROR.target();
        target.overscan = true;
        let window = target.resolve(Route::Mirror, Capabilities::PLAYER).unwrap();
        let args = video_args(ARGS, window);
        assert!(!args.contains("-fs") && !args.contains("crop="));
        target.fullscreen = true;
        let fullscreen = target.resolve(Route::Mirror, Capabilities::PLAYER).unwrap();
        assert_eq!(video_args(ARGS, fullscreen), format!("-fs {args}"));
        assert!(!SOUND_ARGS.contains("-fs"));
    }

    #[test]
    fn forced_decoder_never_falls_back_or_reaches_the_sound_player() {
        use crate::output::video::{
            Capabilities,
            renderer::{Decoder, Stage},
        };
        let mut target = Profile::MIRROR.target();
        target.decoder = Decoder::Software;
        let profile = target.resolve(Route::Mirror, Capabilities::PLAYER).unwrap();
        let missing = Script::new("no-h264", "echo 'V..... h264_other'");
        assert_eq!(missing.player().check_video(profile), Err(Stage::Decoder));
        let lacks_scale = Script::new("no-scale", "echo 'V..... h264'");
        assert_eq!(
            lacks_scale.player().check_video(profile),
            Err(Stage::Converter)
        );
        let ready = Script::new(
            "complete",
            "for name in h264 scale format setsar pad; do echo ... $name; done",
        );
        let player = ready.player();
        assert_eq!(player.check_video(profile), Ok(()));
        assert!(player.for_sound(None).with_profile(profile).is_err());
        assert!(video_args(ARGS, profile).contains("-vcodec h264"));
    }

    #[test]
    fn a_missing_or_failing_player_is_refused_at_startup() {
        assert!(Player::find("/nonexistent/openplayd-player").is_err());
        assert!(Player::find("false").is_err());
    }

    #[test]
    fn a_stalled_player_ends_the_stream_and_closes_promptly() {
        let script = Script::new("stalled", "exec sleep 60");
        let player = script.player();
        let mut window = player.open().unwrap();
        assert!(player.open().is_err(), "one window at a time");

        let start = Instant::now();
        let chunk = vec![0; 1024 * 1024];
        let accepted = (0..64).take_while(|_| window.write_all(&chunk).is_ok());
        // The chunk stuck in the pipe still counts against the limit.
        assert_eq!(accepted.count(), 32);
        drop(window);
        assert!(start.elapsed() < Duration::from_secs(10));
        drop(player.open().unwrap());
    }

    #[test]
    fn stalled_sound_is_dropped_and_closes_promptly() {
        let script = Script::new("mute", "exec sleep 60");
        let player = script.player().for_sound(None);
        let start = Instant::now();
        let mut sound = player.open().unwrap();
        for _ in 0..1000 {
            sound.write_all(&[0; size_of::<eld::Pcm>()]).unwrap();
        }
        assert!(sound.queued.load(Ordering::SeqCst) <= SOUND_LIMIT);
        drop(sound);
        assert!(start.elapsed() < Duration::from_secs(10));
    }

    #[cfg(feature = "discovery")]
    #[test]
    fn music_backpressure_is_not_acknowledged_as_lossless() {
        let script = Script::new("music-full", "exec sleep 60");
        let player = script.player().for_sound(None);
        let mut sound = player.open().unwrap();
        let failure = (0..1000).find_map(|_| sound.write_lossless(&[0; 1408]).err());
        assert_eq!(failure.unwrap().kind(), io::ErrorKind::WouldBlock);
        drop(sound);
        drop(player.open().unwrap());
    }

    /// Found by QA: a queue that was full when the player exited never drained,
    /// so every later write was taken for a stall and dropped.
    #[test]
    fn sound_fails_once_a_stalled_player_exits() {
        let script = Script::new("stall-exit", "exec sleep 1");
        let mut sound = script.player().for_sound(None).open().unwrap();
        let end = Instant::now() + Duration::from_secs(10);
        while sound.write_all(&[0; size_of::<eld::Pcm>()]).is_ok() {
            assert!(Instant::now() < end, "writes never failed");
            thread::sleep(Duration::from_millis(1));
        }
    }

    #[cfg(feature = "direct")]
    #[test]
    fn pictures_wait_for_a_stalled_window() {
        let script = Script::new("pictures", "exec sleep 2");
        let player = script.player().for_pictures(crate::direct::Picture {
            width: 1280,
            height: 720,
            rate: 30,
        });
        let mut window = player.open().unwrap();
        let picture = vec![0; 1280 * 720 * 3 / 2];
        for _ in 0..PICTURE_LIMIT {
            window.write_all(&picture).unwrap();
        }
        let refusal = window.write(&picture).unwrap_err();
        assert_eq!(refusal.kind(), io::ErrorKind::WouldBlock);
        window.flush().unwrap();
        let end = Instant::now() + Duration::from_secs(10);
        while window.flush().is_ok() {
            assert!(Instant::now() < end, "the exit went unnoticed");
            thread::sleep(Duration::from_millis(10));
        }
    }

    #[test]
    fn sound_reaches_the_player_as_a_wav_stream() {
        let name = format!("openplayd-sound-{}.wav", std::process::id());
        let copy = std::env::temp_dir().join(name);
        let script = Script::new("wav", &format!("exec cat > '{}'", copy.display()));
        let mut sound = script.player().for_sound(None).open().unwrap();
        sound.write_all(&[1, 2, 3, 4]).unwrap();
        let end = Instant::now() + Duration::from_secs(10);
        let mut written = Vec::new();
        while written.len() < 48 && Instant::now() < end {
            written = fs::read(&copy).unwrap_or_default();
            thread::sleep(Duration::from_millis(10));
        }
        drop(sound);
        let _ = fs::remove_file(&copy);
        assert_eq!(written.len(), 48);
        assert_eq!(&written[..4], b"RIFF");
        // PCM, 2 channels, 44100 Hz, 176400 bytes/s, 4 bytes per frame, 16 bits.
        let format = [1, 0, 2, 0, 0x44, 0xac, 0, 0, 0x10, 0xb1, 2, 0, 4, 0, 16, 0];
        assert_eq!(written[20..36], format);
        assert_eq!(&written[36..40], b"data");
        assert_eq!(written[44..], [1, 2, 3, 4]);
    }

    /// Behaves like `ffplay` with one output called `Desk`, which is the default.
    const ONE_OUTPUT: &str = "cat > /dev/null\n\
        [ \"${SDL_AUDIO_DEVICE_NAME-Desk}\" = Desk ] || echo 'audio open failed' >&2";

    #[test]
    fn unsupported_pcm_startup_option_fails_the_output_check() {
        let script = Script::new(
            "no-pcm-option",
            "for arg do [ \"$arg\" != -nofind_stream_info ] || exit 1; done\ncat > /dev/null",
        );
        let error = script.player().for_sound(None).check_sound().unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::Other);
    }

    #[test]
    fn a_sound_output_is_checked_by_its_exact_name() {
        let script = Script::new("outputs", ONE_OUTPUT);
        let player = script.player();
        let check = |name: Option<&str>| player.for_sound(name.map(Into::into)).check_sound();
        check(None).unwrap();
        check(Some("Desk")).unwrap();
        for name in ["desk", "Des", "Desk 2"] {
            let error = check(Some(name)).unwrap_err();
            assert_eq!(error.kind(), io::ErrorKind::NotFound);
        }
    }

    #[test]
    fn a_player_that_ignores_the_chosen_output_is_refused() {
        let script = Script::new("ignores", "cat > /dev/null");
        let player = script.player();
        player.for_sound(None).check_sound().unwrap();
        let error = player.for_sound(Some("Desk".into())).check_sound();
        assert_eq!(error.unwrap_err().kind(), io::ErrorKind::Unsupported);
    }

    #[test]
    fn a_player_without_any_output_is_refused() {
        let script = Script::new("silent", "echo 'audio open failed' >&2");
        let error = script.player().for_sound(None).check_sound().unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::NotFound);
    }

    /// Found by QA: a player that failed once, then ignored the name, passed.
    #[test]
    fn a_failing_player_does_not_count_as_refusing_a_name() {
        let script = Script::new("failing", "exit 1");
        let player = script.player();
        for name in [None, Some("Desk".into())] {
            let error = player.for_sound(name).check_sound().unwrap_err();
            assert_eq!(error.kind(), io::ErrorKind::Other);
        }
    }

    /// Found by QA: the check waited for as long as anything held the error pipe.
    #[test]
    fn a_wrapper_that_leaves_a_process_running_does_not_block_the_check() {
        let script = Script::new("holds", "sleep 6 &\nexit 0");
        let player = script.player().for_sound(None);
        let start = Instant::now();
        let error = player.opens(None, Duration::from_millis(500)).unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::TimedOut);
        assert!(start.elapsed() < Duration::from_secs(4));
    }

    #[test]
    fn a_player_that_floods_errors_is_refused() {
        let script = Script::new("floods", "exec yes >&2");
        let error = script.player().for_sound(None).check_sound().unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::InvalidData);
    }

    /// Found by QA: a name set for this process replaced the default output.
    #[test]
    fn the_default_output_ignores_an_inherited_name() {
        let player = Script::new("inherits", "").player().for_sound(None);
        let command = player.command(SOUND_ARGS, None);
        let name = command
            .get_envs()
            .find(|(name, _)| *name == DEVICE_VARIABLE);
        assert_eq!(name, Some((DEVICE_VARIABLE.as_ref(), None)));
    }

    #[test]
    fn mirrored_sound_goes_to_the_chosen_output() {
        let name = format!("openplayd-device-{}.txt", std::process::id());
        let copy = std::env::temp_dir().join(name);
        let body = format!(
            "printf %s \"$SDL_AUDIO_DEVICE_NAME\" > '{}'\nexec sleep 60",
            copy.display()
        );
        let script = Script::new("device", &body);
        let chosen = "Speakers (Realtek(R) Audio)";
        let sound = script.player().for_sound(Some(chosen.into()));
        let window = sound.open().unwrap();
        let end = Instant::now() + Duration::from_secs(10);
        let mut written = String::new();
        while written != chosen && Instant::now() < end {
            written = fs::read_to_string(&copy).unwrap_or_default();
            thread::sleep(Duration::from_millis(10));
        }
        drop(window);
        let _ = fs::remove_file(&copy);
        assert_eq!(written, chosen);
    }

    #[test]
    fn a_wrapper_that_leaves_its_player_running_does_not_block_closing() {
        // Without `exec`, killing the script leaves `sleep` holding the pipe.
        let script = Script::new("wrapper", "sleep 6\nexit 0");
        let player = script.player();
        let mut window = player.open().unwrap();
        window.write_all(&vec![0; 4 * 1024 * 1024]).unwrap();
        thread::sleep(Duration::from_millis(500));

        let start = Instant::now();
        drop(window);
        assert!(start.elapsed() < Duration::from_secs(4));
        assert!(player.open().is_err(), "the old player is still there");
        let end = Instant::now() + Duration::from_secs(20);
        while player.open().is_err() {
            assert!(Instant::now() < end, "the player was never released");
            thread::sleep(Duration::from_millis(50));
        }
    }

    /// Found by QA: a wrapped player was sent the whole queue after closing.
    #[test]
    fn closing_discards_the_queue_even_behind_a_wrapper() {
        let name = format!("openplayd-queue-{}.h264", std::process::id());
        let copy = std::env::temp_dir().join(name);
        // The player starts reading only after the window has closed.
        let body = format!("(sleep 3; exec cat > '{}') <&0\nexit 0", copy.display());
        let script = Script::new("queue", &body);
        let player = script.player();
        let mut window = player.open().unwrap();
        for _ in 0..16 {
            window.write_all(&vec![0; 1024 * 1024]).unwrap();
        }
        thread::sleep(Duration::from_millis(500));
        drop(window);
        let end = Instant::now() + Duration::from_secs(20);
        while player.open().is_err() {
            assert!(Instant::now() < end, "the player was never released");
            thread::sleep(Duration::from_millis(50));
        }
        thread::sleep(Duration::from_millis(500));
        let received = fs::metadata(&copy).unwrap().len();
        let _ = fs::remove_file(&copy);
        assert!(received <= 1024 * 1024, "got {received} bytes");
    }

    #[test]
    fn closing_the_window_fails_later_writes() {
        let script = Script::new("closed", "exit 0");
        let mut window = script.player().open().unwrap();
        let end = Instant::now() + Duration::from_secs(10);
        while window.write_all(&[0; 1024]).is_ok() {
            assert!(Instant::now() < end, "writes never failed");
            thread::sleep(Duration::from_millis(10));
        }
    }

    #[test]
    fn a_closed_window_is_noticed_without_writing() {
        let script = Script::new("quiet", "exec sleep 1");
        let mut window = script.player().open().unwrap();
        window.flush().unwrap();
        let end = Instant::now() + Duration::from_secs(10);
        while window.flush().is_ok() {
            assert!(Instant::now() < end, "the exit went unnoticed");
            thread::sleep(Duration::from_millis(10));
        }
    }
}
