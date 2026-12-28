//! Optional local CLI presentation. Never direct sender text to logs, a pipe
//! or redirected stdout. Tests render into memory only.
use super::{Cover, Metadata, Sink};
use std::{
    fmt::Write as _,
    fs::File,
    io::{self, Write},
    sync::atomic::{AtomicBool, Ordering},
};

// A second authorized socket may not overwrite or clear the first one's screen.
static TAKEN: AtomicBool = AtomicBool::new(false);
const ENTER: &str = "\x1b[?1049h";
const ERASE: &str = "\x1b[0m\x1b[2J\x1b[H";
const LEAVE: &str = "\x1b[0m\x1b[2J\x1b[?1049l";

/// An explicitly selected ANSI truecolor terminal. Never created by default.
/// Requires an exclusive music session and a Unix controlling terminal. Opens
/// a separate nonblocking descriptor without changing any terminal settings.
pub struct Terminal {
    tty: File,
    visible: bool,
}

impl Terminal {
    #[cfg(unix)]
    pub fn open() -> io::Result<Self> {
        use std::{fs::OpenOptions, io::IsTerminal, os::unix::fs::OpenOptionsExt};
        let tty = OpenOptions::new()
            .write(true)
            .custom_flags(nix::libc::O_NONBLOCK | nix::libc::O_NOCTTY)
            .open("/dev/tty")?;
        if !tty.is_terminal() {
            return Err(io::ErrorKind::Unsupported.into());
        }
        if TAKEN.swap(true, Ordering::AcqRel) {
            return Err(io::ErrorKind::WouldBlock.into());
        }
        Ok(Self {
            tty,
            visible: false,
        })
    }

    #[cfg(not(unix))]
    pub fn open() -> io::Result<Self> {
        Err(io::ErrorKind::Unsupported.into())
    }
}

impl Sink for Terminal {
    fn present(&mut self, metadata: &Metadata, cover: Option<&Cover>) {
        let frame = render(!self.visible, metadata, cover);
        self.visible = true;
        if self.tty.write_all(frame.as_bytes()).is_err() {
            self.clear();
        }
    }

    fn clear(&mut self) {
        if self.visible && self.tty.write_all(LEAVE.as_bytes()).is_ok() {
            self.visible = false;
        }
    }
}

impl Drop for Terminal {
    fn drop(&mut self) {
        self.clear();
        TAKEN.store(false, Ordering::Release);
    }
}

fn render(enter: bool, metadata: &Metadata, cover: Option<&Cover>) -> String {
    let mut frame = String::with_capacity(4096);
    if enter {
        frame.push_str(ENTER);
    }
    frame.push_str(ERASE);
    if let Some(cover) = cover
        .filter(|image| super::parse::rgba_len(image.width, image.height) == Some(image.rgba.len()))
    {
        // Fit inside 16 x 8 terminal cells (about twice as high as wide).
        // Draw only the validated RGBA pixels, never embedded image metadata.
        let (width, height) = (cover.width as usize, cover.height as usize);
        let scale = width.max(height);
        let cols = (16 * width / scale).max(1);
        let rows = (8 * height / scale).max(1);
        for y in 0..rows {
            for x in 0..cols {
                let start = 4 * (width * (height * y / rows) + width * x / cols);
                let rgba = &cover.rgba[start..start + 4];
                let channel = |i: usize| u16::from(rgba[i]) * u16::from(rgba[3]) / 255;
                let _ = write!(
                    frame,
                    "\x1b[48;2;{};{};{}m ",
                    channel(0),
                    channel(1),
                    channel(2)
                );
            }
            frame.push_str("\x1b[0m\r\n");
        }
    }
    for (label, value) in [
        ("Title", &metadata.title),
        ("Artist", &metadata.artist),
        ("Album", &metadata.album),
    ] {
        if let Some(text) = value {
            let _ = write!(frame, "{label}: ");
            // Also defend callers constructing Metadata directly, without DMAP.
            frame.extend(text.chars().take(32).filter(|c| {
                !c.is_control() && !matches!(c,'\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
            }));
            frame.push_str("\r\n");
        }
    }
    frame
}

#[test]
fn in_memory_terminal_frames_are_bounded_and_do_not_replay_escape_sequences() {
    let metadata = Metadata {
        title: Some("song\x1b[2J\n".into()),
        artist: Some("artist".into()),
        album: Some("album".into()),
    };
    let cover = Cover {
        width: 1,
        height: 1,
        rgba: vec![255, 128, 0, 255],
        encoded: b"do not write".to_vec(),
        content_type: "image/png",
    };
    let frame = render(true, &metadata, Some(&cover));
    assert!(frame.starts_with(ENTER));
    assert!(frame.contains("\x1b[48;2;255;128;0m "));
    assert!(frame.contains("Title: song[2J\r\nArtist: artist\r\nAlbum: album"));
    assert!(!frame.contains("do not write"));
    assert!(frame.len() < 4096);
    let next = render(false, &metadata, None);
    assert!(next.starts_with(ERASE));
    assert!(!next.contains("48;2;"));
}
