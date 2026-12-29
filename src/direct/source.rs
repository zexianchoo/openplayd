//! Turns a sender's link into something the relay can serve.
use super::{
    Reason,
    fetch::{Failure, Fetcher, Retry},
    playlist::{self, MAX_PLAYLIST, Media, Playlist},
    target::{Scheme, Target},
};
use std::{io::Read, time::Duration};

/// Which demuxer reads a file. The decoder is told, so it never guesses.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Mp4,
    Matroska,
    Transport,
}

impl Kind {
    pub fn demuxer(self) -> &'static str {
        match self {
            Self::Mp4 => "mov",
            Self::Matroska => "matroska",
            Self::Transport => "mpegts",
        }
    }

    /// Recognizes a file by its first 12 bytes or more.
    pub fn of(bytes: &[u8]) -> Option<Self> {
        if bytes.first() == Some(&0x47) && bytes.get(188).is_none_or(|b| *b == 0x47) {
            return Some(Self::Transport);
        }
        if bytes.starts_with(&[0x1a, 0x45, 0xdf, 0xa3]) {
            return Some(Self::Matroska);
        }
        let boxes: [&[u8]; 11] = [
            b"ftyp", b"styp", b"moof", b"sidx", b"moov", b"emsg", b"prft", b"mdat", b"free",
            b"skip", b"wide",
        ];
        boxes.contains(&bytes.get(4..8)?).then_some(Self::Mp4)
    }
}

#[derive(Debug)]
pub enum Source {
    File {
        target: Target,
        size: u64,
        kind: Kind,
    },
    Playlists {
        video: Media,
        sound: Option<Media>,
    },
}

impl Source {
    pub fn duration(&self) -> Option<Duration> {
        match self {
            Self::File { .. } => None,
            Self::Playlists { video, .. } => Some(video.duration),
        }
    }
}

/// What loading needs from the session that asked for it.
pub trait Host {
    /// Asks the sender for a playlist that only it can read.
    fn ask(&self, target: &Target) -> Result<Vec<u8>, Reason>;
    /// Waits, and returns false once the result is no longer wanted.
    fn pause(&self, time: Duration) -> bool;
    /// Something arrived.
    fn progress(&self);
}

/// `height` is the tallest picture worth fetching.
pub fn load(
    target: &Target,
    height: u32,
    fetcher: &Fetcher,
    host: &dyn Host,
    hls: &super::Hls,
) -> Result<Source, Reason> {
    // The playlist URL itself can also contain a signature. Refuse before
    // probing it, not just when following the first encrypted segment.
    if hls.aes128() && super::fetch::verbose_http() {
        return Err(Reason::Denied);
    }
    let loader = Loader {
        hls,
        height,
        fetcher,
        host,
    };
    if !matches!(target.scheme(), Scheme::Sender(_))
        && !target.file().ends_with(".m3u8")
        && let Some(file) = loader.file(target)?
    {
        return Ok(file);
    }
    match loader.playlist(target)? {
        Playlist::Media(video) => Ok(Source::Playlists { video, sound: None }),
        Playlist::Master(choice) => Ok(Source::Playlists {
            video: loader.media(target, &choice.video)?,
            sound: choice
                .sound
                .map(|sound| loader.media(target, &sound))
                .transpose()?,
        }),
    }
}

struct Loader<'a> {
    hls: &'a super::Hls,
    height: u32,
    fetcher: &'a Fetcher,
    host: &'a dyn Host,
}

impl Loader<'_> {
    fn retry<T>(&self, mut attempt: impl FnMut() -> Result<T, Failure>) -> Result<T, Reason> {
        let mut retry = Retry::default();
        loop {
            match attempt() {
                Ok(value) => {
                    self.host.progress();
                    return Ok(value);
                }
                Err(Failure::Final(reason)) => return Err(reason),
                Err(Failure::Temporary) => {
                    let pause = retry.pause().ok_or(Reason::Unavailable)?;
                    if !self.host.pause(pause) {
                        return Err(Reason::Unavailable);
                    }
                }
            }
        }
    }

    /// `None` if it is a playlist without the usual name.
    fn file(&self, target: &Target) -> Result<Option<Source>, Reason> {
        let (target, partial, start) = self.retry(|| {
            let mut opened = self.fetcher.open(target, Some((0, Some(512))))?;
            let mut start = Vec::new();
            let read = opened.body.by_ref().take(512).read_to_end(&mut start);
            read.map_err(|_| Failure::Temporary)?;
            Ok((opened.target, opened.partial, start))
        })?;
        if start.starts_with(b"#EXTM3U") {
            return Ok(None);
        }
        let kind = Kind::of(&start).ok_or(Reason::Unsupported)?;
        // Seeking needs ranges.
        let (0, size) = partial.ok_or(Reason::Unsupported)? else {
            return Err(Reason::Unsupported);
        };
        Ok(Some(Source::File { target, size, kind }))
    }

    fn playlist(&self, target: &Target) -> Result<Playlist, Reason> {
        let (base, text) = match target.scheme() {
            Scheme::Sender(_) => {
                let text = self.host.ask(target)?;
                self.host.progress();
                (target.clone(), text)
            }
            _ => self.retry(|| self.fetcher.read(target, None, MAX_PLAYLIST))?,
        };
        playlist::parse(&text, &base, self.height, self.hls)
    }

    fn media(&self, master: &Target, target: &Target) -> Result<Media, Reason> {
        // Only the sender's own playlists may name more of them.
        let asks = |target: &Target| matches!(target.scheme(), Scheme::Sender(_));
        if asks(target) && !asks(master) {
            return Err(Reason::Denied);
        }
        match self.playlist(target)? {
            Playlist::Media(media) => Ok(media),
            Playlist::Master(_) => Err(Reason::Unsupported),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::direct::{
        target::Policy,
        testing::{Origin, Range, Reply},
    };
    use std::{cell::RefCell, thread};

    /// A sender with one playlist, `mlhls://localhost/master.m3u8`.
    #[derive(Default)]
    struct Sender {
        master: String,
        asked: RefCell<Vec<String>>,
        gone: bool,
    }

    impl Host for Sender {
        fn ask(&self, target: &Target) -> Result<Vec<u8>, Reason> {
            self.asked.borrow_mut().push(target.to_string());
            match target.file() {
                "/master.m3u8" => Ok(self.master.clone().into()),
                "/v.m3u8" => Ok(MEDIA.into()),
                _ => Err(Reason::Unavailable),
            }
        }
        fn pause(&self, time: Duration) -> bool {
            thread::sleep(time);
            !self.gone
        }
        fn progress(&self) {}
    }

    const MEDIA: &str = "#EXTM3U\n#EXTINF:4,\na.ts\n#EXT-X-ENDLIST\n";
    const MP4: &[u8] = b"\0\0\0\x18ftypisom0123456789";

    fn try_load(origin: &Origin, target: &Target, host: &Sender) -> Result<Source, Reason> {
        let fetcher = Fetcher::new(Policy::public().allowing([origin.address]));
        load(target, 1080, &fetcher, host, &Default::default())
    }

    fn pages(path: &str, range: Range) -> Reply {
        match path {
            "/master.m3u8" => Reply::ok(
                b"#EXTM3U\n#EXT-X-MEDIA:TYPE=AUDIO,GROUP-ID=\"a\",URI=\"/s.m3u8\"\n\
                  #EXT-X-STREAM-INF:BANDWIDTH=1,AUDIO=\"a\"\nv.m3u8\n",
            ),
            "/v.m3u8" | "/s.m3u8" => Reply::ok(MEDIA.as_bytes()),
            "/unnamed" => Reply::ranged(MEDIA.as_bytes(), range),
            "/nested.m3u8" => Reply::ok(b"#EXTM3U\n#EXT-X-STREAM-INF:BANDWIDTH=1\nmaster.m3u8\n"),
            "/borrows.m3u8" => {
                Reply::ok(b"#EXTM3U\n#EXT-X-STREAM-INF:BANDWIDTH=1\nmlhls://localhost/v.m3u8\n")
            }
            "/film.mp4" => Reply::ranged(MP4, range),
            "/whole.mp4" => Reply::ok(MP4),
            "/page" => Reply::ranged(b"<html>not a video</html>", range),
            "/big.m3u8" => Reply::ok(&vec![b'\n'; MAX_PLAYLIST + 1]),
            "/moved.m3u8" => Reply::redirect("/v.m3u8"),
            _ => Reply::status(403),
        }
    }

    #[test]
    fn files_and_playlists_are_told_apart() {
        let origin = Origin::new(pages);
        let host = Sender::default();
        let load = |path| try_load(&origin, &origin.target(path), &host);
        let Source::File { size, kind, .. } = load("/film.mp4").unwrap() else {
            panic!("a file");
        };
        assert_eq!((size, kind), (MP4.len() as u64, Kind::Mp4));
        for (path, sound) in [
            ("/master.m3u8", true),
            ("/unnamed", false),
            ("/moved.m3u8", false),
        ] {
            let source = load(path).unwrap();
            assert_eq!(source.duration(), Some(Duration::from_secs(4)), "{path}");
            assert!(matches!(source, Source::Playlists { sound: s, .. } if s.is_some() == sound));
        }
        for (path, reason) in [
            ("/whole.mp4", Reason::Unsupported),
            ("/page", Reason::Unsupported),
            ("/nested.m3u8", Reason::Unsupported),
            ("/borrows.m3u8", Reason::Denied),
            ("/big.m3u8", Reason::TooLarge),
            ("/none", Reason::Unavailable),
        ] {
            assert_eq!(load(path).unwrap_err(), reason, "{path}");
        }
        assert!(host.asked.borrow().is_empty());
    }

    #[test]
    fn the_sender_supplies_only_its_own_playlists() {
        let origin = Origin::new(pages);
        let host = Sender {
            master: "#EXTM3U\n#EXT-X-STREAM-INF:BANDWIDTH=1\nmlhls://localhost/v.m3u8\n".into(),
            ..Sender::default()
        };
        let target = Target::parse("mlhls://localhost/master.m3u8").unwrap();
        let Source::Playlists { video, sound: None } = try_load(&origin, &target, &host).unwrap()
        else {
            panic!("one playlist");
        };
        // The relay refuses this one, because the sender does not serve segments.
        assert_eq!(
            video.segments[0].resource.target.to_string(),
            "mlhls://localhost/a.ts"
        );
        assert_eq!(
            *host.asked.borrow(),
            ["mlhls://localhost/master.m3u8", "mlhls://localhost/v.m3u8"]
        );
        assert!(origin.hits().is_empty());
    }

    #[test]
    fn loading_stops_when_nobody_wants_it() {
        let origin = Origin::new(|_, _| Reply::status(404));
        let host = Sender {
            gone: true,
            ..Sender::default()
        };
        assert!(try_load(&origin, &origin.target("/v.m3u8"), &host).is_err());
        assert_eq!(origin.hits().len(), 1);
    }

    #[test]
    fn files_are_recognized_by_content() {
        assert_eq!(Kind::of(MP4), Some(Kind::Mp4));
        assert_eq!(Kind::of(&[0x47; 200]), Some(Kind::Transport));
        assert_eq!(Kind::of(b"\x1a\x45\xdf\xa3"), Some(Kind::Matroska));
        let mut broken = [0x47; 200];
        broken[188] = 0;
        for bytes in [
            &b"#EXTM3U\n"[..],
            b"<?xml version",
            b"ffconcat version",
            b"",
            &broken,
        ] {
            assert_eq!(Kind::of(bytes), None);
        }
    }
}
