//! Shows mirrored H.264 in an `ffplay` window and plays mirrored sound with a
//! second `ffplay`, one of each at a time. Writes only queue, so a stalled player
//! cannot block teardown.
use crate::media::eld;
use std::{
    ffi::OsString,
    io::{self, Write},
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

/// The sample format is in the WAV header, because the options that set it
/// differ between FFmpeg versions.
const SOUND_ARGS: &str = "-hide_banner -loglevel quiet -autoexit -nodisp -fflags nobuffer -probesize 32 \
                          -analyzeduration 0 -f wav -i -";

#[derive(Clone, Copy, PartialEq, Eq)]
enum Media {
    Video,
    Sound,
}

/// A player program that has been found to run.
pub struct Player {
    program: OsString,
    media: Media,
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
            media: Media::Video,
            busy: Arc::default(),
        })
    }

    /// The same program for the PCM of [`eld`], on the system's sound output.
    pub fn for_sound(&self) -> Self {
        Self {
            program: self.program.clone(),
            media: Media::Sound,
            busy: Arc::default(),
        }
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
        };
        let mut child = Command::new(&self.program)
            .args(args.split_ascii_whitespace())
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()?;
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
        let player = script.player().for_sound();
        let start = Instant::now();
        let mut sound = player.open().unwrap();
        for _ in 0..1000 {
            sound.write_all(&[0; size_of::<eld::Pcm>()]).unwrap();
        }
        assert!(sound.queued.load(Ordering::SeqCst) <= SOUND_LIMIT);
        drop(sound);
        assert!(start.elapsed() < Duration::from_secs(10));
    }

    /// Found by QA: a queue that was full when the player exited never drained,
    /// so every later write was taken for a stall and dropped.
    #[test]
    fn sound_fails_once_a_stalled_player_exits() {
        let script = Script::new("stall-exit", "exec sleep 1");
        let mut sound = script.player().for_sound().open().unwrap();
        let end = Instant::now() + Duration::from_secs(10);
        while sound.write_all(&[0; size_of::<eld::Pcm>()]).is_ok() {
            assert!(Instant::now() < end, "writes never failed");
            thread::sleep(Duration::from_millis(1));
        }
    }

    #[test]
    fn sound_reaches_the_player_as_a_wav_stream() {
        let name = format!("openplayd-sound-{}.wav", std::process::id());
        let copy = std::env::temp_dir().join(name);
        let script = Script::new("wav", &format!("exec cat > '{}'", copy.display()));
        let mut sound = script.player().for_sound().open().unwrap();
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
