use super::Error::{self, InvalidPlaylist, PlaylistLimit};
use std::time::Duration;

pub(super) const MAX_PLAYLIST_BYTES: usize = 64 * 1024;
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
        let target = integer(target)?;
        if let Some(line) = lines.next_if(|s| s.starts_with("#EXT-X-MEDIA-SEQUENCE:")) {
            let sequence = line
                .strip_prefix("#EXT-X-MEDIA-SEQUENCE:")
                .ok_or(InvalidPlaylist)?;
            if !sequence.bytes().all(|b| b.is_ascii_digit()) || sequence.parse::<u64>().is_err() {
                return Err(InvalidPlaylist);
            }
        }
        lines.next_if_eq(&"#EXT-X-PLAYLIST-TYPE:VOD");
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
            // FFmpeg emits an integer target rounded to the nearest second.
            let rounded = (duration + Duration::from_millis(500)).as_secs();
            if duration.is_zero() || rounded > u64::from(target) || !fixture_name(uri) {
                return Err(InvalidPlaylist);
            }
            segments.push(Segment {
                duration,
                uri: uri.to_owned(),
            });
        }
        Err(InvalidPlaylist)
    }

    pub(super) fn starts(&self) -> Vec<Duration> {
        let mut next = Duration::ZERO;
        self.0
            .iter()
            .map(|segment| {
                let start = next;
                next += segment.duration;
                start
            })
            .collect()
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

// FFmpeg writes six decimal places. Keep segment boundaries exact.
fn duration(s: &str) -> Result<Duration, Error> {
    let (whole, micros) = match s.split_once('.') {
        Some((whole, fraction)) if fraction.len() <= 6 => (
            whole,
            integer(fraction)? * 10u32.pow(6 - fraction.len() as u32),
        ),
        Some(_) => return Err(InvalidPlaylist),
        None => (s, 0),
    };
    Ok(Duration::new(integer(whole)?.into(), micros * 1_000))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn manifest(entries: &str) -> String {
        format!("#EXTM3U\n#EXT-X-TARGETDURATION:2\n{entries}#EXT-X-ENDLIST\n")
    }

    #[test]
    fn subsecond_boundary_selects_next_segment_exactly() {
        let text = manifest("#EXTINF:0.1,\na.ts\n#EXTINF:0.001,\nb.ts\n");
        let list = Playlist::parse(&text.replace('\n', "\r\n")).unwrap();
        assert_eq!(
            list.locate(Duration::from_millis(100)),
            Ok(("b.ts", Duration::ZERO))
        );
        assert_eq!(
            list.locate(Duration::from_millis(101)),
            Err(Error::OutOfRange)
        );
        assert_eq!(list.locate(Duration::MAX), Err(Error::OutOfRange));
    }

    #[test]
    fn rejects_malformed_durations_nonlocal_names_and_unsupported_tags() {
        for value in [
            "0",
            "0.000",
            "-1",
            "1.0000001",
            "NaN",
            "1.",
            "2.501",
            "4294967296",
        ] {
            let text = manifest(&format!("#EXTINF:{value},\na.ts\n"));
            assert_eq!(Playlist::parse(&text).err(), Some(InvalidPlaylist));
        }
        for uri in [
            "",
            "..",
            "../a.ts",
            "a\\b",
            "/a.ts",
            "https://invalid.test/a",
            "a?b",
            "a%20b",
            "a\rX",
            &"a".repeat(MAX_NAME_BYTES + 1),
        ] {
            let text = manifest(&format!("#EXTINF:1,\n{uri}\n"));
            assert_eq!(Playlist::parse(&text).err(), Some(InvalidPlaylist));
        }
        let valid = manifest("#EXTINF:1,\na.ts\n");
        for text in [
            manifest(""),
            valid.replace("#EXTM3U", ""),
            valid.replace("#EXT-X-ENDLIST", ""),
            valid.replace("#EXTINF", "#EXT-X-KEY:METHOD=NONE\n#EXTINF"),
            valid + "junk",
        ] {
            assert_eq!(Playlist::parse(&text).err(), Some(InvalidPlaylist));
        }
    }

    #[test]
    fn limits_bytes_and_segment_count_independently() {
        let entry = "#EXTINF:1,\na.ts\n";
        let mut full = manifest(&entry.repeat(MAX_SEGMENTS));
        full.push_str(&"\n".repeat(MAX_PLAYLIST_BYTES - full.len()));
        assert!(Playlist::parse(&full).is_ok());
        full.push('\n');
        assert_eq!(Playlist::parse(&full).err(), Some(PlaylistLimit));
        let extra = manifest(&entry.repeat(MAX_SEGMENTS + 1));
        assert_eq!(Playlist::parse(&extra).err(), Some(PlaylistLimit));
    }
}
