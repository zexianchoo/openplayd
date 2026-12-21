use super::Error::{self, InvalidPlaylist, PlaylistLimit};
use std::time::Duration;

const MAX_PLAYLIST_BYTES: usize = 64 * 1024;
const MAX_SEGMENTS: usize = 512;
const MAX_NAME_BYTES: usize = 128;

struct Segment {
    duration: Duration,
    uri: String,
}

pub(super) struct Playlist(Vec<Segment>);

// Parse only the finite, flat fixture profile. Never skip unrecognized tags:
// a segment may otherwise require processing that this controller cannot do.
impl Playlist {
    pub(super) fn parse(text: &str) -> Result<Self, Error> {
        if text.len() > MAX_PLAYLIST_BYTES {
            return Err(PlaylistLimit);
        }
        let mut lines = text.lines().filter(|line| !line.is_empty()).peekable();
        if lines.next() != Some("#EXTM3U") {
            return Err(InvalidPlaylist);
        }
        lines.next_if_eq(&"#EXT-X-VERSION:3");
        let target = lines
            .next()
            .and_then(|line| line.strip_prefix("#EXT-X-TARGETDURATION:"))
            .ok_or(InvalidPlaylist)?;
        let target = Duration::from_secs(integer(target)?.into());
        let mut segments = Vec::new();
        while let Some(line) = lines.next() {
            if line == "#EXT-X-ENDLIST" && !segments.is_empty() && lines.peek().is_none() {
                return Ok(Self(segments));
            }
            if segments.len() == MAX_SEGMENTS {
                return Err(PlaylistLimit);
            }
            let seconds = line
                .strip_prefix("#EXTINF:")
                .and_then(|s| s.strip_suffix(','))
                .ok_or(InvalidPlaylist)?;
            let duration = duration(seconds)?;
            let uri = lines.next().ok_or(InvalidPlaylist)?;
            if duration.is_zero() || duration > target || !fixture_name(uri) {
                return Err(InvalidPlaylist);
            }
            segments.push(Segment {
                duration,
                uri: uri.to_owned(),
            });
        }
        Err(InvalidPlaylist)
    }

    pub(super) fn locate(&self, mut position: Duration) -> Result<(&str, Duration), Error> {
        for segment in &self.0 {
            if position < segment.duration {
                return Ok((&segment.uri, position));
            }
            position -= segment.duration;
        }
        Err(Error::OutOfRange)
    }
}

fn fixture_name(uri: &str) -> bool {
    !uri.is_empty()
        && uri.len() <= MAX_NAME_BYTES
        && !uri.starts_with('.')
        && uri
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-'))
}

fn integer(s: &str) -> Result<u32, Error> {
    if !s.bytes().all(|b| b.is_ascii_digit()) {
        return Err(InvalidPlaylist);
    }
    s.parse().map_err(|_| InvalidPlaylist)
}

// Millisecond precision without floating-point rounding at segment boundaries.
fn duration(s: &str) -> Result<Duration, Error> {
    let (whole, millis) = match s.split_once('.') {
        Some((whole, fraction)) if fraction.len() <= 3 => (
            whole,
            integer(fraction)? * 10u32.pow(3 - fraction.len() as u32),
        ),
        Some(_) => return Err(InvalidPlaylist),
        None => (s, 0),
    };
    Ok(Duration::new(integer(whole)?.into(), millis * 1_000_000))
}
