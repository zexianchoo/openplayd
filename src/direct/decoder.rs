//! Runs FFmpeg to turn the relay's stream into raw pictures and sound.
//!
//! It is told the demuxer and may only use HTTP over TCP, to an address that the
//! relay made up. Both queues are bounded, so a paused video stops it.
use super::{Picture, relay::Start};
use std::{
    collections::VecDeque,
    ffi::OsStr,
    io::{self, Read},
    process::{Child, Command, Stdio},
    sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError, mpsc},
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};

pub const SAMPLE_RATE: u64 = 44_100;
/// Two channels of 16 bits.
pub const SAMPLE_BYTES: usize = 4;
/// Decoded pictures that wait, by memory and by count.
const PICTURE_BYTES: usize = 40 * 1024 * 1024;
const PICTURES: usize = 30;
/// About 45 s of sound, more than any sane file puts ahead of its pictures.
const SOUND_BYTES: usize = 8 * 1024 * 1024;
const REPORT_LIMIT: u64 = 256 * 1024;

#[derive(Default)]
struct Queues {
    pictures: VecDeque<Vec<u8>>,
    sound: VecDeque<u8>,
    pictures_done: bool,
    sound_done: bool,
    closed: bool,
}

#[derive(Default)]
struct Feed {
    queues: Mutex<Queues>,
    changed: Condvar,
}

impl Feed {
    fn lock(&self) -> MutexGuard<'_, Queues> {
        self.queues.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Waits for room, and returns `None` once nobody wants more.
    fn room(&self, full: impl Fn(&Queues) -> bool) -> Option<MutexGuard<'_, Queues>> {
        let queues = self
            .changed
            .wait_while(self.lock(), |queues| !queues.closed && full(queues))
            .unwrap_or_else(PoisonError::into_inner);
        (!queues.closed).then_some(queues)
    }
}

/// Dropping this stops FFmpeg and discards what it decoded.
pub struct Decoder {
    child: Child,
    feed: Arc<Feed>,
    readers: Vec<JoinHandle<()>>,
    capacity: usize,
}

/// What can be shown right now.
#[derive(Clone, Copy, Debug, Default)]
pub struct Level {
    pub pictures: usize,
    pub sound: usize,
    pub pictures_done: bool,
    pub sound_done: bool,
    /// No more pictures fit, so no sound will follow either.
    pub full: bool,
}

fn command(program: &OsStr, start: &Start) -> Command {
    let mut command = Command::new(program);
    command
        .args(["-nostdin", "-hide_banner", "-nostats"])
        .args(["-protocol_whitelist", "http,tcp", "-f", start.demuxer])
        .stdin(Stdio::null())
        .stderr(Stdio::piped());
    if start.demuxer == "hls" {
        // Otherwise it asks for the next segment early and shows nothing until
        // that arrives. The relay already fetches ahead.
        command.args(["-http_multiple", "0"]);
    }
    command
}

impl Decoder {
    pub fn start(
        program: &OsStr,
        start: &Start,
        picture: Picture,
        sound: bool,
        profile: Option<crate::output::video::Profile>,
    ) -> io::Result<Self> {
        let Picture {
            width,
            height,
            rate,
        } = picture;
        let skip = format!("{:.6}", start.skip.as_secs_f64());
        // FFmpeg's own HLS seek starts at the next keyframe, which can be a whole
        // segment late. The relay already begins at the right segment.
        let trims = start.demuxer == "hls" && !start.skip.is_zero();
        let trim = |a: &str| match trims {
            true => format!("{a}trim=start={skip},{a}setpts=PTS-{skip}/TB,"),
            false => String::new(),
        };
        let mut command = command(program, start);
        command.args(["-loglevel", "quiet"]);
        if !trims && !start.skip.is_zero() {
            command.args(["-ss", &skip]);
        }
        if profile.is_some_and(|p| {
            p.target().decoder == crate::output::video::renderer::Decoder::Software
        }) {
            command.args(["-c:v", "h264"]);
        }
        command.args(["-i", &start.url, "-map", "0:V:0", "-vf"]);
        // Frame `n` is always the picture at `n / rate`.
        let geometry = match profile {
            Some(profile) => profile.geometry(),
            None => format!(
                "scale=trunc(iw*sar/2)*2:ih,\
             scale={width}:{height}:force_original_aspect_ratio=decrease:force_divisible_by=2,\
             pad={width}:{height}:(ow-iw)/2:(oh-ih)/2,setsar=1,format=yuv420p"
            ),
        };
        command.arg(format!("{}fps={rate}:start_time=0,{geometry}", trim("")));
        command.args(["-fps_mode", "passthrough", "-f", "rawvideo", "pipe:1"]);
        if sound {
            // Sample `n` is always the sound at `n / SAMPLE_RATE`. Nothing else is
            // written to stderr at this log level.
            command.args(["-map", "0:a:0", "-ac", "2", "-af"]);
            command.arg(format!(
                "{}aresample={SAMPLE_RATE}:async=1:first_pts=0{}",
                trim("a"),
                profile
                    .map(|p| p.audio_filter(SAMPLE_RATE))
                    .unwrap_or_default()
            ));
            command.args(["-f", "s16le", "pipe:2"]);
        }
        let mut child = command.stdout(Stdio::piped()).spawn()?;
        let (pictures, samples) = (child.stdout.take(), child.stderr.take());
        let size = picture.bytes();
        let mut decoder = Self {
            child,
            feed: Arc::default(),
            readers: Vec::new(),
            capacity: (PICTURE_BYTES / size).clamp(3, PICTURES),
        };
        let (mut pictures, mut samples) = (
            pictures.ok_or(io::ErrorKind::BrokenPipe)?,
            samples.ok_or(io::ErrorKind::BrokenPipe)?,
        );
        let (feed, capacity) = (decoder.feed.clone(), decoder.capacity);
        decoder.readers.push(thread::Builder::new().spawn(move || {
            let mut bytes = vec![0; size];
            while pictures.read_exact(&mut bytes).is_ok() {
                let Some(mut queues) = feed.room(|q| q.pictures.len() >= capacity) else {
                    return;
                };
                queues.pictures.push_back(bytes.clone());
            }
            feed.lock().pictures_done = true;
        })?);
        let feed = decoder.feed.clone();
        decoder.readers.push(thread::Builder::new().spawn(move || {
            let mut bytes = [0; 16 * 1024];
            while let Ok(count @ 1..) = samples.read(&mut bytes) {
                let Some(mut queues) = feed.room(|q| q.sound.len() >= SOUND_BYTES) else {
                    return;
                };
                if sound {
                    queues.sound.extend(&bytes[..count]);
                }
            }
            feed.lock().sound_done = true;
        })?);
        Ok(decoder)
    }

    pub fn level(&self) -> Level {
        let queues = self.feed.lock();
        Level {
            pictures: queues.pictures.len(),
            sound: queues.sound.len() / SAMPLE_BYTES,
            pictures_done: queues.pictures_done,
            sound_done: queues.sound_done,
            full: queues.pictures.len() >= self.capacity,
        }
    }

    pub fn picture(&self) -> Option<Vec<u8>> {
        let picture = self.feed.lock().pictures.pop_front();
        self.feed.changed.notify_all();
        picture
    }

    /// Gives back a picture that could not be shown yet.
    pub fn put_back(&self, picture: Vec<u8>) {
        self.feed.lock().pictures.push_front(picture);
    }

    /// At most `samples` samples for both channels.
    pub fn sound(&self, samples: usize) -> Vec<u8> {
        let mut queues = self.feed.lock();
        let whole = queues.sound.len() / SAMPLE_BYTES;
        let bytes = queues
            .sound
            .drain(..samples.min(whole) * SAMPLE_BYTES)
            .collect();
        drop(queues);
        self.feed.changed.notify_all();
        bytes
    }

    /// Whether FFmpeg ended well, once it has.
    pub fn ended(&mut self) -> Option<bool> {
        match self.child.try_wait() {
            Ok(status) => status.map(|status| status.success()),
            Err(_) => Some(false),
        }
    }
}

impl Drop for Decoder {
    fn drop(&mut self) {
        self.feed.lock().closed = true;
        self.feed.changed.notify_all();
        let _ = self.child.kill();
        let _ = self.child.wait();
        // Both pipes are closed now, unless a wrapper left a process behind.
        let end = Instant::now() + Duration::from_millis(500);
        for reader in self.readers.drain(..) {
            while !reader.is_finished() && Instant::now() < end {
                thread::sleep(Duration::from_millis(1));
            }
            if reader.is_finished() {
                let _ = reader.join();
            }
        }
    }
}

/// What FFmpeg says about an input.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Description {
    pub codec: Option<crate::output::video::stats::Codec>,
    pub millifps: Option<u32>,
    pub duration: Option<Duration>,
    pub pictures: bool,
    pub sound: bool,
}

/// Opens the input without decoding it. `None` if it failed or is no longer
/// `wanted`.
pub fn describe(program: &OsStr, start: &Start, wanted: impl Fn() -> bool) -> Option<Description> {
    let mut child = command(program, start)
        .args(["-loglevel", "info", "-i", &start.url])
        .stdout(Stdio::null())
        .spawn()
        .ok()?;
    let (sender, report) = mpsc::channel();
    let stderr = child.stderr.take();
    let reader = thread::Builder::new().spawn(move || {
        let mut text = Vec::new();
        if let Some(stderr) = stderr {
            let _ = stderr.take(REPORT_LIMIT).read_to_end(&mut text);
        }
        let _ = sender.send(text);
    });
    let text = loop {
        match report.recv_timeout(Duration::from_millis(20)) {
            Ok(text) => break Some(text),
            Err(mpsc::RecvTimeoutError::Timeout) if wanted() => {}
            Err(_) => break None,
        }
    };
    // It has no output, so it always reports an error when it exits by itself.
    let _ = child.kill();
    let _ = child.wait();
    if let Ok(reader) = reader {
        let _ = reader.join();
    }
    Some(read_description(&String::from_utf8_lossy(&text?)))
}

fn read_description(text: &str) -> Description {
    let mut out = Description::default();
    for line in text.lines().map(str::trim_start) {
        if let Some(rest) = line.strip_prefix("Duration: ") {
            out.duration = out.duration.or(clock(rest.split(',').next().unwrap_or("")));
        } else if line.starts_with("Stream #0:") {
            if !out.pictures
                && !line.contains("(attached pic)")
                && let Some((_, video)) = line.split_once(": Video: ")
            {
                use crate::output::video::stats::Codec;
                out.pictures = true;
                out.codec = Some(if video.split([' ', ',']).next() == Some("h264") {
                    Codec::H264
                } else {
                    Codec::Other
                });
                out.millifps = video.split(',').find_map(|field| {
                    let fps = field.trim().strip_suffix(" fps")?.parse::<f64>().ok()?;
                    (fps > 0.0 && fps <= 255.0).then_some((fps * 1000.0).round() as u32)
                });
            }
            out.sound |= line.contains(": Audio: ") && !line.contains(": Audio: none");
        }
    }
    out
}

/// `HH:MM:SS.cc`
fn clock(text: &str) -> Option<Duration> {
    let mut parts = text.splitn(3, ':');
    let hours: u32 = parts.next()?.parse().ok()?;
    let minutes: u32 = parts.next()?.parse().ok()?;
    let seconds: f64 = parts.next()?.parse().ok()?;
    let total = f64::from(hours) * 3600.0 + f64::from(minutes) * 60.0 + seconds;
    Duration::try_from_secs_f64(total)
        .ok()
        .filter(|d| !d.is_zero())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn descriptions_come_from_ffmpegs_own_lines() {
        let text = "Input #0, mov, from 'x':\n  Metadata:\n    title           : Duration: 99:00:00\n\
            \x20 Duration: 01:02:03.50, start: 0.000000, bitrate: 1 kb/s\n\
            \x20 Stream #0:0[0x1](und): Video: h264 (High), yuv420p, 1x1, 29.97 fps\n\
            \x20 Stream #0:1(und): Audio: aac (LC), 44100 Hz\n";
        assert_eq!(
            read_description(text),
            Description {
                duration: Some(Duration::from_millis(3_723_500)),
                pictures: true,
                codec: Some(crate::output::video::stats::Codec::H264),
                millifps: Some(29970),
                sound: true,
            }
        );
        let song = "  Duration: N/A, start: 0\n  Stream #0:0: Audio: mp3\n\
            \x20 Stream #0:1: Video: mjpeg, 9x9 (attached pic)\n";
        assert_eq!(
            read_description(song),
            Description {
                duration: None,
                pictures: false,
                codec: None,
                millifps: None,
                sound: true,
            }
        );
        assert_eq!(read_description("x: Invalid data"), Description::default());
    }
}
