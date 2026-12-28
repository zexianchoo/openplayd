//! Bounded parsing of finite HLS playlists into checked targets.
//!
//! Nothing from the original text reaches the decoder, which only sees names
//! that the relay made up.
//!
//! The condensed segment lists of YouTube's app were learned from UxPlay
//! 026f9ba0a59d41002958e32f594c50d4be12c687, `lib/airplay_video.c`
//! (LGPL-2.1-or-later, Copyright (c) 2024 fduncanh). Rewritten for this parser
//! on 2026-12-26.
use super::{
    Hls, Reason,
    target::{Scheme, Target},
};
use std::{collections::HashMap, sync::Arc, time::Duration};

pub const MAX_PLAYLIST: usize = 2 * 1024 * 1024;
const MAX_SEGMENTS: usize = 20_000;
/// Relative references can repeat a long base in every segment and key tag.
const MAX_EXPANDED: usize = 64 * 1024 * 1024;
const MAX_VARIANTS: usize = 128;
const MAX_LENGTH: Duration = Duration::from_secs(24 * 3600);

/// Bytes to fetch: a whole resource, or `length` bytes from `offset`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Resource {
    pub target: Target,
    pub range: Option<(u64, u64)>,
    pub encryption: Option<Encryption>,
}

/// Per-segment metadata, never key material. Segments share the key target.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Encryption {
    pub key: Arc<Target>,
    pub iv: [u8; 16],
}

#[derive(Clone, Debug)]
pub struct Segment {
    pub resource: Resource,
    pub start: Duration,
    pub duration: Duration,
    /// Index into [`Media::maps`].
    pub map: Option<usize>,
    pub discontinuity: bool,
}

#[derive(Clone, Debug, Default)]
pub struct Media {
    pub segments: Vec<Segment>,
    pub maps: Vec<Resource>,
    pub duration: Duration,
}

impl Media {
    /// The segment that holds `position`, or the last one.
    pub fn at(&self, position: Duration) -> usize {
        self.segments
            .partition_point(|segment| segment.start <= position)
            .saturating_sub(1)
    }
}

/// What to fetch for a master playlist.
#[derive(Debug, PartialEq, Eq)]
pub struct Choice {
    pub video: Target,
    /// Present only when sound is in its own playlist.
    pub sound: Option<Target>,
}

#[derive(Debug)]
pub enum Playlist {
    Master(Choice),
    Media(Media),
}

/// `height` is the tallest picture worth fetching.
pub fn parse(text: &[u8], base: &Target, height: u32, hls: &Hls) -> Result<Playlist, Reason> {
    if text.len() > MAX_PLAYLIST {
        return Err(Reason::TooLarge);
    }
    let text = std::str::from_utf8(text).map_err(|_| Reason::Unsupported)?;
    let mut lines = Vec::new();
    let mut encrypted = false;
    let mut ended = false;
    for raw in text.lines() {
        let line = raw.trim_end_matches([' ', '\t', '\r']);
        if line.is_empty() {
            continue;
        }
        // Inspect even tags that a master or an early ENDLIST would skip.
        // A misspelled key directive must never silently become a comment.
        if resembles(line, "#EXT-X-SESSION-KEY") {
            return Err(Reason::Protected);
        }
        if resembles(line, "#EXT-X-KEY") {
            if ended || raw != line || !line.starts_with("#EXT-X-KEY:") {
                return Err(Reason::Unsupported);
            }
            if line != "#EXT-X-KEY:METHOD=NONE" {
                if !hls.aes128() {
                    return Err(Reason::Protected);
                }
                encrypted = true;
            }
        }
        ended |= line == "#EXT-X-ENDLIST";
        lines.push(line);
    }
    let ["#EXTM3U", lines @ ..] = lines.as_slice() else {
        return Err(Reason::Unsupported);
    };
    if lines.iter().any(|l| l.starts_with("#EXT-X-DEFINE:")) {
        return Err(Reason::Unsupported);
    }
    match lines.iter().any(|l| l.starts_with("#EXT-X-STREAM-INF:")) {
        true if lines.iter().any(|l| l.starts_with("#EXT-X-KEY:")) => Err(Reason::Protected),
        true => master(lines, base, height, hls).map(Playlist::Master),
        false => {
            let sequence = if encrypted {
                original_sequence(lines)?
            } else {
                0
            };
            media(lines, base, sequence).map(Playlist::Media)
        }
    }
}

fn resembles(line: &str, tag: &str) -> bool {
    line.trim_start()
        .get(..tag.len())
        .is_some_and(|prefix| prefix.eq_ignore_ascii_case(tag))
}

/// An attribute list. Quotes are removed from values.
fn attributes(list: &str) -> Result<HashMap<&str, &str>, Reason> {
    parse_attributes(list, false)
}

fn parse_attributes(list: &str, key: bool) -> Result<HashMap<&str, &str>, Reason> {
    let mut out = HashMap::new();
    let mut rest = list;
    while !rest.is_empty() {
        let (name, after) = rest.split_once('=').ok_or(Reason::Unsupported)?;
        // For keys, check the exact spelling and type before removing quotes.
        if key
            && !matches!(
                (name, after.starts_with('"')),
                ("METHOD" | "IV", false) | ("URI" | "KEYFORMAT" | "KEYFORMATVERSIONS", true)
            )
        {
            return Err(Reason::Unsupported);
        }
        let (value, after) = match after.strip_prefix('"') {
            Some(quoted) => {
                let (value, after) = quoted.split_once('"').ok_or(Reason::Unsupported)?;
                if !after.is_empty() && !after.starts_with(',') {
                    return Err(Reason::Unsupported);
                }
                (value, after.strip_prefix(',').unwrap_or_default())
            }
            None => after.split_once(',').unwrap_or((after, "")),
        };
        if out.insert(name.trim(), value).is_some() {
            return Err(Reason::Unsupported);
        }
        rest = after;
    }
    Ok(out)
}

/// An active EXT-X-KEY, before the segment's original sequence is known.
struct Key {
    target: Arc<Target>,
    iv: Option<[u8; 16]>,
}

fn secure(target: &Target) -> bool {
    match target.scheme() {
        Scheme::Https => true,
        // The fetch policy must still allow this exact fixture origin.
        Scheme::Http => target.address().is_some_and(|ip| ip.is_loopback()),
        Scheme::Sender(_) => false,
    }
}

fn key(list: &str, base: &Target) -> Result<Key, Reason> {
    if list.ends_with(',') {
        return Err(Reason::Unsupported);
    }
    let fields = parse_attributes(list, true)?;
    if fields.get("METHOD") != Some(&"AES-128")
        || fields.get("KEYFORMAT").is_some_and(|f| *f != "identity")
        || fields.get("KEYFORMATVERSIONS").is_some_and(|v| *v != "1")
    {
        return Err(Reason::Protected);
    }
    let uri = fields.get("URI").ok_or(Reason::Unsupported)?;
    if uri.is_empty() || uri.contains('#') || uri.contains("{$") {
        return Err(Reason::Unsupported);
    }
    let target = base.join(uri).ok_or(Reason::Denied)?;
    if !secure(base) || target.scheme() != base.scheme() || target.socket() != base.socket() {
        return Err(Reason::Denied);
    }
    let iv = fields
        .get("IV")
        .map(|text| {
            let digits = text
                .strip_prefix("0x")
                .or_else(|| text.strip_prefix("0X"))
                .filter(|s| s.len() == 32 && s.bytes().all(|b| b.is_ascii_hexdigit()))
                .ok_or(Reason::Unsupported)?;
            u128::from_str_radix(digits, 16)
                .map(u128::to_be_bytes)
                .map_err(|_| Reason::Unsupported)
        })
        .transpose()?;
    Ok(Key {
        target: Arc::new(target),
        iv,
    })
}

/// Only a full playlist with an unambiguous starting number can supply IVs.
fn original_sequence(lines: &[&str]) -> Result<u64, Reason> {
    let mut sequence = None;
    let mut saw_segment = false;
    for line in lines {
        if resembles(line, "#EXT-X-MEDIA-SEQUENCE") {
            let value = line
                .strip_prefix("#EXT-X-MEDIA-SEQUENCE:")
                .ok_or(Reason::Unsupported)?;
            if sequence.is_some()
                || saw_segment
                || value.len() > 20
                || !value.bytes().all(|b| b.is_ascii_digit())
            {
                return Err(Reason::Unsupported);
            }
            sequence = Some(value.parse().map_err(|_| Reason::Unsupported)?);
        } else if line.starts_with("#EXT-X-SKIP:")
            || line.starts_with("#EXT-X-PART:")
            || (line.starts_with("#EXT-X-PLAYLIST-TYPE:") && *line != "#EXT-X-PLAYLIST-TYPE:VOD")
        {
            return Err(Reason::Unsupported);
        }
        saw_segment |= !line.starts_with('#');
    }
    Ok(sequence.unwrap_or_default())
}

impl Key {
    fn segment(&self, target: &Target, number: u64) -> Result<Encryption, Reason> {
        if !secure(target)
            || (self.target.scheme() == &Scheme::Https && target.scheme() == &Scheme::Http)
        {
            return Err(Reason::Denied);
        }
        if !target
            .file()
            .rsplit_once('.')
            .is_some_and(|(_, ext)| ext.eq_ignore_ascii_case("ts"))
        {
            return Err(Reason::Unsupported);
        }
        Ok(Encryption {
            key: Arc::clone(&self.target),
            iv: self.iv.unwrap_or_else(|| u128::from(number).to_be_bytes()),
        })
    }
}

fn master(lines: &[&str], base: &Target, height: u32, hls: &Hls) -> Result<Choice, Reason> {
    struct Variant<'a> {
        uri: &'a str,
        audio: Option<&'a str>,
        /// Compared in order, larger is better.
        rank: (bool, bool, i64, bool, u64),
    }
    let mut variants = Vec::new();
    let mut sounds = Vec::new();
    let mut lines = lines.iter();
    while let Some(line) = lines.next() {
        if let Some(list) = line.strip_prefix("#EXT-X-MEDIA:") {
            let list = attributes(list)?;
            if list.get("TYPE") == Some(&"AUDIO") {
                sounds.push(list);
            }
        } else if let Some(list) = line.strip_prefix("#EXT-X-STREAM-INF:") {
            let list = attributes(list)?;
            let uri = lines
                .next()
                .filter(|l| !l.starts_with('#'))
                .ok_or(Reason::Unsupported)?;
            let tall: i64 = list
                .get("RESOLUTION")
                .and_then(|size| size.split_once('x')?.1.parse::<u32>().ok())
                .unwrap_or(0)
                .into();
            let fits = tall <= i64::from(height);
            let codecs = list.get("CODECS").copied();
            let shows = codecs.is_none_or(|codecs| {
                codecs
                    .split(',')
                    .any(|codec| !matches!(codec.trim().get(..4), Some("mp4a" | "ac-3" | "ec-3")))
            });
            if !shows {
                continue;
            }
            let easy = codecs.is_none_or(|c| c.contains("avc1") || c.contains("avc3"));
            let smooth = list
                .get("FRAME-RATE")
                .and_then(|rate| rate.parse::<f64>().ok())
                .is_none_or(|rate| rate < 31.0);
            let bandwidth = list.get("BANDWIDTH").and_then(|b| b.parse().ok());
            variants.push(Variant {
                uri,
                audio: list.get("AUDIO").copied(),
                rank: (
                    easy,
                    fits,
                    if fits { tall } else { -tall },
                    smooth,
                    bandwidth.unwrap_or(0),
                ),
            });
        }
        if variants.len() + sounds.len() > MAX_VARIANTS {
            return Err(Reason::TooLarge);
        }
    }
    // A missing group is not an in-band track. Resolve the group before
    // ranking the variant, without fetching any unselected playlists.
    let (best, sound) = variants
        .into_iter()
        .filter_map(|variant| {
            let Some(group) = variant.audio else {
                return Some((variant, None));
            };
            let members = sounds.iter().filter(|s| s.get("GROUP-ID") == Some(&group));
            // The decoder can only address one in-band audio track unambiguously.
            let muxed = members.clone().filter(|s| !s.contains_key("URI")).count();
            let selected = members
                .filter(|s| match s.get("URI") {
                    Some(uri) => !uri.is_empty(),
                    None => muxed == 1,
                })
                .min_by_key(|s| {
                    let yes = |name| s.get(name) == Some(&"YES");
                    hls.rank(
                        s.get("LANGUAGE").copied().unwrap_or_default(),
                        yes("ORIGINAL"),
                        yes("DEFAULT"),
                    )
                })?;
            Some((variant, selected.get("URI").copied()))
        })
        .max_by_key(|(variant, _)| variant.rank)
        .ok_or(Reason::Unsupported)?;
    let join = |uri: &str| base.join(uri).ok_or(Reason::Denied);
    Ok(Choice {
        video: join(best.uri)?,
        sound: sound.map(join).transpose()?,
    })
}

/// A base and parameter names that segment lines leave out.
struct Condensed<'a> {
    base: &'a str,
    names: Vec<&'a str>,
    prefix: &'a str,
}

impl<'a> Condensed<'a> {
    fn parse(list: &'a str) -> Result<Self, Reason> {
        let list = attributes(list)?;
        let field = |name| {
            list.get(name)
                .copied()
                .filter(|value| !value.is_empty())
                .ok_or(Reason::Unsupported)
        };
        Ok(Self {
            base: field("BASE-URI")?,
            names: field("PARAMS")?.split(',').collect(),
            prefix: field("PREFIX")?,
        })
    }

    /// `PREFIX` then one value per name, `/` between them. The last value keeps
    /// whatever follows.
    fn expand(&self, line: &str) -> Option<String> {
        let mut values = line
            .strip_prefix(self.prefix)?
            .splitn(self.names.len(), '/');
        let mut out = self.base.to_owned();
        for name in &self.names {
            out.push('/');
            out.push_str(name);
            out.push('/');
            out.push_str(values.next()?);
        }
        Some(out)
    }
}

fn seconds(text: &str) -> Result<Duration, Reason> {
    text.trim()
        .parse()
        .ok()
        .and_then(|seconds: f64| Duration::try_from_secs_f64(seconds).ok())
        .filter(|duration| *duration <= MAX_LENGTH)
        .ok_or(Reason::Unsupported)
}

/// `length[@offset]`, continuing after the previous range of the same resource.
fn byte_range(
    text: &str,
    target: &Target,
    previous: Option<&Resource>,
) -> Result<(u64, u64), Reason> {
    let number = |text: &str| text.parse::<u64>().map_err(|_| Reason::Unsupported);
    let (length, offset) = match text.split_once('@') {
        Some((length, offset)) => (number(length)?, number(offset)?),
        None => {
            let next = previous
                .filter(|previous| previous.target == *target)
                .and_then(|previous| previous.range)
                .and_then(|(offset, length)| offset.checked_add(length));
            (number(text)?, next.ok_or(Reason::Unsupported)?)
        }
    };
    if length == 0 || offset.checked_add(length).is_none() {
        return Err(Reason::Unsupported);
    }
    Ok((offset, length))
}

fn media(lines: &[&str], base: &Target, sequence: u64) -> Result<Media, Reason> {
    let mut out = Media::default();
    let mut condensed = None;
    let mut active = None;
    let (mut duration, mut range, mut map, mut discontinuity) = (None, None, None, false);
    let (mut finished, mut expanded) = (false, 0);
    for line in lines {
        if let Some(list) = line.strip_prefix("#EXT-X-KEY:") {
            active = if list == "METHOD=NONE" {
                None
            } else {
                let next = key(list, base)?;
                expanded += next.target.size();
                if expanded > MAX_EXPANDED {
                    return Err(Reason::TooLarge);
                }
                Some(next)
            };
        } else if let Some(value) = line.strip_prefix("#EXTINF:") {
            let value = value.split(',').next().unwrap_or_default();
            duration = Some(seconds(value)?);
        } else if let Some(value) = line.strip_prefix("#EXT-X-BYTERANGE:") {
            range = Some(value);
        } else if let Some(list) = line.strip_prefix("#EXT-X-MAP:") {
            if active.is_some() {
                return Err(Reason::Unsupported);
            }
            let list = attributes(list)?;
            let uri = list.get("URI").ok_or(Reason::Unsupported)?;
            let target = base.join(uri).ok_or(Reason::Denied)?;
            let range = list
                .get("BYTERANGE")
                .map(|range| byte_range(range, &target, None))
                .transpose()?;
            let resource = Resource {
                target,
                range,
                encryption: None,
            };
            if out.maps.last() != Some(&resource) {
                if out.maps.len() == MAX_VARIANTS {
                    return Err(Reason::TooLarge);
                }
                out.maps.push(resource);
            }
            map = Some(out.maps.len() - 1);
        } else if let Some(list) = line.strip_prefix("#YT-EXT-CONDENSED-URL:") {
            condensed = Some(Condensed::parse(list)?);
        } else if *line == "#EXT-X-DISCONTINUITY" {
            discontinuity = true;
        } else if *line == "#EXT-X-ENDLIST" {
            finished = true;
            break;
        } else if matches!(*line, "#EXT-X-GAP" | "#EXT-X-I-FRAMES-ONLY") {
            return Err(Reason::Unsupported);
        } else if line.starts_with('#') {
            // Players must ignore tags they do not know.
        } else {
            let duration = duration.take().ok_or(Reason::Unsupported)?;
            let full = condensed.as_ref().and_then(|c| c.expand(line));
            let target = base
                .join(full.as_deref().unwrap_or(line))
                .ok_or(Reason::Denied)?;
            expanded += target.size();
            if out.segments.len() == MAX_SEGMENTS || expanded > MAX_EXPANDED {
                return Err(Reason::TooLarge);
            }
            // Count clear segments too. The relay may renumber on seek.
            let number = sequence
                .checked_add(out.segments.len() as u64)
                .ok_or(Reason::Unsupported)?;
            let encryption = if let Some(key) = &active {
                if map.is_some() || range.is_some() {
                    return Err(Reason::Unsupported);
                }
                Some(key.segment(&target, number)?)
            } else {
                None
            };
            let range = range
                .take()
                .map(|r| byte_range(r, &target, out.segments.last().map(|s| &s.resource)))
                .transpose()?;
            out.segments.push(Segment {
                resource: Resource {
                    target,
                    range,
                    encryption,
                },
                start: out.duration,
                duration,
                map,
                discontinuity: std::mem::take(&mut discontinuity),
            });
            out.duration += duration;
            if out.duration > MAX_LENGTH {
                return Err(Reason::TooLarge);
            }
        }
    }
    // Without an end, this is a live stream.
    if !finished || out.duration.is_zero() {
        return Err(Reason::Unsupported);
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn base() -> Target {
        Target::parse("https://h.test/v/index.m3u8?t=1").unwrap()
    }

    fn read(body: &str) -> Result<Playlist, Reason> {
        parse(
            format!("#EXTM3U\n{body}").as_bytes(),
            &base(),
            1080,
            &Hls::default(),
        )
    }

    fn list(body: &str) -> Result<Media, Reason> {
        match read(body)? {
            Playlist::Media(media) => Ok(media),
            Playlist::Master(_) => panic!("not a media playlist"),
        }
    }

    fn choice(body: &str) -> Choice {
        match read(body).unwrap() {
            Playlist::Master(choice) => choice,
            Playlist::Media(_) => panic!("not a master playlist"),
        }
    }

    #[test]
    fn segments_keep_exact_starts_ranges_and_maps() {
        let media = list(
            "#EXT-X-VERSION:7\r\n#EXT-X-UNKNOWN:1\r\n#EXT-X-MAP:URI=\"a.mp4\",BYTERANGE=\"10@0\"\r\n\
             #EXTINF:2.5,title\r\n#EXT-X-BYTERANGE:100@10\r\na.mp4\r\n\
             #EXTINF:2,\r\n#EXT-X-BYTERANGE:50\r\na.mp4\r\n\
             #EXT-X-DISCONTINUITY\r\n#EXTINF:1,\r\nhttps://other.test/b.ts\r\n#EXT-X-ENDLIST\r\n",
        )
        .unwrap();
        assert_eq!(media.duration, Duration::from_millis(5500));
        assert_eq!(media.maps[0].range, Some((0, 10)));
        let ranges: Vec<_> = media.segments.iter().map(|s| s.resource.range).collect();
        assert_eq!(ranges, [Some((10, 100)), Some((110, 50)), None]);
        assert!(media.segments[2].discontinuity && !media.segments[1].discontinuity);
        assert_eq!(
            media.segments[2].resource.target.to_string(),
            "https://other.test/b.ts"
        );
        for (at, index) in [(0, 0), (2499, 0), (2500, 1), (4500, 2), (99_000, 2)] {
            assert_eq!(media.at(Duration::from_millis(at)), index, "{at}");
        }
    }

    #[test]
    fn protected_live_and_malformed_lists_are_refused() {
        let segment = "#EXTINF:1,\na.ts\n";
        let end = "#EXT-X-ENDLIST\n";
        assert!(list(&format!("#EXT-X-KEY:METHOD=NONE\n{segment}{end}")).is_ok());
        for (body, reason) in [
            (
                format!("{segment}#EXT-X-KEY:METHOD=AES-128,URI=\"k\"\n{segment}{end}"),
                Reason::Protected,
            ),
            (
                format!("#EXT-X-KEY:METHOD=SAMPLE-AES,URI=\"skd://k\"\n{segment}{end}"),
                Reason::Protected,
            ),
            (
                "#EXT-X-SESSION-KEY:METHOD=SAMPLE-AES,URI=\"skd://k\"\n\
                 #EXT-X-STREAM-INF:BANDWIDTH=1\na.m3u8\n"
                    .into(),
                Reason::Protected,
            ),
            (segment.into(), Reason::Unsupported),
            (end.into(), Reason::Unsupported),
            (format!("a.ts\n{end}"), Reason::Unsupported),
            (format!("#EXTINF:-1,\na.ts\n{end}"), Reason::Unsupported),
            (format!("#EXTINF:NaN,\na.ts\n{end}"), Reason::Unsupported),
            (format!("#EXTINF:1e99,\na.ts\n{end}"), Reason::Unsupported),
            (
                format!("#EXTINF:1,\n#EXT-X-BYTERANGE:5\na.ts\n{end}"),
                Reason::Unsupported,
            ),
            (
                format!("#EXTINF:1,\n#EXT-X-BYTERANGE:5@18446744073709551615\na.ts\n{end}"),
                Reason::Unsupported,
            ),
            (
                format!("#EXTINF:1,\nfile:///etc/passwd\n{end}"),
                Reason::Denied,
            ),
            (
                format!("#EXT-X-DEFINE:NAME=\"a\",VALUE=\"b\"\n{segment}{end}"),
                Reason::Unsupported,
            ),
        ] {
            assert_eq!(list(&body).unwrap_err(), reason, "{body}");
        }
        assert_eq!(
            parse(b"<html>", &base(), 1080, &Hls::default()).unwrap_err(),
            Reason::Unsupported
        );
    }

    #[test]
    fn ambiguous_keys_never_mean_clear() {
        for tag in [
            "#EXT-X-SESSION-KEY:METHOD=NONE",
            "#EXT-X-KEY",
            "#EXT-X-KEY :METHOD=AES-128,URI=\"k\"",
            "#ext-x-key:METHOD=AES-128,URI=\"k\"",
            "#EXT-X-KEY:METHOD=\"NONE\"",
            "#EXT-X-KEY:METHOD=NONE,URI=\"k\"",
            "#EXT-X-KEY:METHOD=NONE,",
        ] {
            let body = format!("{tag}\n#EXTINF:1,\na.ts\n#EXT-X-ENDLIST");
            assert!(list(&body).is_err());
            assert!(opted_in(&base(), &body).is_err());
        }
    }

    fn opted_in(base: &Target, body: &str) -> Result<Playlist, Reason> {
        parse(
            format!("#EXTM3U\n{body}").as_bytes(),
            base,
            1080,
            &Hls::default().with_aes128(),
        )
    }

    const KEY: &str = "#EXT-X-KEY:METHOD=AES-128,URI=\"k\"\n";
    const TS: &str = "#EXTINF:1,\na.ts\n";
    const END: &str = "#EXT-X-ENDLIST\n";

    #[test]
    fn keys_rotate_reset_and_keep_original_sequence_across_discontinuities() {
        let body = format!(
            "#EXT-X-MEDIA-SEQUENCE:255\n{TS}{KEY}{KEY}{TS}#EXT-X-DISCONTINUITY\n{TS}\
             #EXT-X-KEY:URI=\"../next?fake=a,b\",KEYFORMAT=\"identity\",METHOD=AES-128,\
             KEYFORMATVERSIONS=\"1\",IV=0xFFEEDDCCBBAA99887766554433221100\n{TS}{TS}\
             #EXT-X-KEY:METHOD=NONE\n{TS}{KEY}{TS}{END}"
        );
        assert_eq!(list(&body).unwrap_err(), Reason::Protected);
        let Playlist::Media(media) = opted_in(&base(), &body).unwrap() else {
            panic!()
        };
        let encryption = |i: usize| media.segments[i].resource.encryption.as_ref();
        assert!(encryption(0).is_none() && encryption(5).is_none());
        let first = encryption(1).unwrap();
        assert_eq!(*first.key, base().join("k").unwrap());
        assert_eq!(first.iv, 256u128.to_be_bytes());
        assert!(Arc::ptr_eq(&first.key, &encryption(2).unwrap().key));
        assert_eq!(encryption(2).unwrap().iv, 257u128.to_be_bytes());
        let next = encryption(3).unwrap();
        assert_eq!(*next.key, base().join("/next?fake=a,b").unwrap());
        assert_eq!(
            next.iv,
            0xffeeddccbbaa99887766554433221100u128.to_be_bytes()
        );
        assert_eq!(encryption(4), Some(next));
        assert_eq!(encryption(6).unwrap().iv, 261u128.to_be_bytes());
        assert!(!format!("{media:?}").contains("fake"));
    }

    #[test]
    fn key_origin_is_the_media_playlist_not_the_segment() {
        for origin in [
            "http://127.0.0.1:8123/v",
            "http://[::1]/v",
            "https://h.test/v",
        ] {
            let base = Target::parse(origin).unwrap();
            let Playlist::Media(media) = opted_in(&base, &format!("{KEY}{TS}{END}")).unwrap()
            else {
                panic!()
            };
            assert_eq!(
                media.segments[0].resource.encryption.as_ref().unwrap().iv,
                [0; 16]
            );
        }
        for origin in ["http://localhost/v", "http://h.test/v", "mlhls://h.test/v"] {
            let base = Target::parse(origin).unwrap();
            assert!(opted_in(&base, &format!("{KEY}{TS}{END}")).is_err());
        }
        for key in [
            "http://h.test:443/k",
            "https://h.test:444/k",
            "//other.test/k",
            "skd://h.test/k",
            "data:,x",
            "#frag",
        ] {
            let body = format!("#EXT-X-KEY:METHOD=AES-128,URI=\"{key}\"\n{TS}{END}");
            assert!(opted_in(&base(), &body).is_err());
        }
        assert!(
            opted_in(
                &base(),
                &format!("{KEY}#EXTINF:1,\nhttps://cdn.test/a.ts?q=1\n{END}")
            )
            .is_ok()
        );
    }

    #[test]
    fn identity_key_attributes_are_strict() {
        for attrs in [
            "METHOD=SAMPLE-AES,URI=\"k\"",
            "METHOD=SAMPLE-AES-CTR,URI=\"k\"",
            "METHOD=AES-128,URI=\"k\",KEYFORMAT=\"com.example.drm\"",
            "METHOD=AES-128,URI=\"k\",KEYFORMATVERSIONS=\"1/2\"",
            "METHOD=AES-128,URI=\"k\",KEYFORMAT=identity",
            "METHOD=AES-128,URI=\"k\",OTHER=x",
            "URI=\"k\"",
            "METHOD=AES-128",
            "METHOD=AES-128,URI=k",
            "METHOD=AES-128,URI=\"\"",
            "METHOD=AES-128,URI=\"k",
            "METHOD=\"AES-128\",URI=\"k\"",
            "METHOD=AES-128, URI=\"k\"",
            "METHOD=AES-128,URI=\"k\",URI=\"k\"",
            "METHOD=AES-128,URI=\"k\",",
            "METHOD=AES-128,URI=\"k\",IV=0x",
            "METHOD=AES-128,URI=\"k\",IV=0x1",
            "METHOD=AES-128,URI=\"k\",IV=0xzz",
            "METHOD=AES-128,URI=\"k\",IV=0x+0000000000000000000000000000000",
            "METHOD=AES-128,URI=\"k\",IV=0x100000000000000000000000000000000",
            "METHOD=AES-128,URI=\"k\",IV=\"0x00000000000000000000000000000000\"",
        ] {
            assert!(opted_in(&base(), &format!("#EXT-X-KEY:{attrs}\n{TS}{END}")).is_err());
        }
    }

    #[test]
    fn only_finite_whole_ts_with_unambiguous_sequence() {
        let seq = "#EXT-X-MEDIA-SEQUENCE:";
        let max = u64::MAX;
        assert!(opted_in(&base(), &format!("{KEY}{seq}{max}\n{TS}{END}")).is_ok());
        for body in [
            format!("{KEY}{TS}"),
            format!("{KEY}#EXT-X-STREAM-INF:BANDWIDTH=1\nv.m3u8\n"),
            "#EXT-X-KEY:METHOD=NONE\n#EXT-X-STREAM-INF:BANDWIDTH=1\nv.m3u8\n".into(),
            format!("{KEY}#EXT-X-PLAYLIST-TYPE:EVENT\n{TS}{END}"),
            format!("{KEY}#EXT-X-SKIP:SKIPPED-SEGMENTS=3\n{TS}{END}"),
            format!("{TS}{END}{KEY}"),
            format!("{KEY}#EXT-X-MAP:URI=\"init\"\n{TS}{END}"),
            format!("#EXT-X-MAP:URI=\"init\"\n{KEY}{TS}{END}"),
            format!("{KEY}#EXT-X-BYTERANGE:16@0\n{TS}{END}"),
            format!("{KEY}#EXTINF:1,\na.m4s\n{END}"),
            format!("{KEY}#EXTINF:1,\nhttp://h.test/a.ts\n{END}"),
            format!("{KEY}#EXTINF:1,\nhttp://127.0.0.1/a.ts\n{END}"),
            format!("{KEY}{seq}{max}\n{TS}{TS}{END}"),
            format!("{KEY}{seq}{max}\n{TS}#EXT-X-KEY:METHOD=NONE\n{TS}{END}"),
            format!("{KEY}{seq}18446744073709551616\n{TS}{END}"),
            format!("{KEY}{seq}+1\n{TS}{END}"),
            format!("{KEY}{seq}0\n{seq}0\n{TS}{END}"),
            format!("{TS}{seq}1\n{KEY}{TS}{END}"),
        ] {
            assert!(opted_in(&base(), &body).is_err());
        }
    }

    #[test]
    fn repeated_relative_keys_share_the_expansion_budget() {
        let base = Target::parse(&format!("https://h.test/{}/v", "a".repeat(8000))).unwrap();
        let repeated = KEY.repeat(MAX_EXPANDED / 8000 + 1);
        let body = format!("{repeated}{TS}{END}");
        assert!(body.len() < MAX_PLAYLIST);
        assert_eq!(opted_in(&base, &body).unwrap_err(), Reason::TooLarge);
    }

    #[test]
    fn size_and_count_are_bounded() {
        let segment = "#EXTINF:1,\na\n";
        let many = |count| format!("{}#EXT-X-ENDLIST\n", segment.repeat(count));
        assert!(list(&many(MAX_SEGMENTS)).is_ok());
        assert_eq!(list(&many(MAX_SEGMENTS + 1)).unwrap_err(), Reason::TooLarge);
        let long = vec![b'\n'; MAX_PLAYLIST + 1];
        assert_eq!(
            parse(&long, &base(), 1080, &Hls::default()).unwrap_err(),
            Reason::TooLarge
        );
        let stretch = "#EXTINF:86000,\na\n#EXTINF:86000,\na\n#EXT-X-ENDLIST\n";
        assert_eq!(list(stretch).unwrap_err(), Reason::TooLarge);
    }

    #[test]
    fn the_best_playable_variant_and_its_sound_are_chosen() {
        let chosen = choice(
            "#EXT-X-MEDIA:TYPE=AUDIO,GROUP-ID=\"a\",NAME=\"x, y\",URI=\"fr.m3u8\"\n\
             #EXT-X-MEDIA:TYPE=AUDIO,GROUP-ID=\"a\",DEFAULT=YES,URI=\"en.m3u8\"\n\
             #EXT-X-MEDIA:TYPE=AUDIO,GROUP-ID=\"b\",DEFAULT=YES,URI=\"no.m3u8\"\n\
             #EXT-X-STREAM-INF:BANDWIDTH=9,RESOLUTION=1920x1080,CODECS=\"vp09.00.40.08\",AUDIO=\"b\"\n9.m3u8\n\
             #EXT-X-STREAM-INF:BANDWIDTH=8,RESOLUTION=3840x2160,CODECS=\"avc1.640033\",AUDIO=\"a\"\n8.m3u8\n\
             #EXT-X-STREAM-INF:BANDWIDTH=7,RESOLUTION=1920x1080,FRAME-RATE=60,CODECS=\"avc1.64002a\",AUDIO=\"a\"\n7.m3u8\n\
             #EXT-X-STREAM-INF:BANDWIDTH=6,RESOLUTION=1920x1080,FRAME-RATE=30,CODECS=\"avc1.640028,mp4a.40.2\",AUDIO=\"a\"\n6.m3u8\n\
             #EXT-X-STREAM-INF:BANDWIDTH=5,RESOLUTION=1280x720,CODECS=\"avc1.64001f\",AUDIO=\"a\"\n5.m3u8\n\
             #EXT-X-STREAM-INF:BANDWIDTH=1,CODECS=\"mp4a.40.2\"\nsound.m3u8\n",
        );
        assert_eq!(chosen.video, base().join("6.m3u8").unwrap());
        assert_eq!(chosen.sound, base().join("en.m3u8"));
        // Sound inside the variant's own segments has no address.
        let muxed = choice(
            "#EXT-X-MEDIA:TYPE=AUDIO,GROUP-ID=\"a\",DEFAULT=YES\n\
             #EXT-X-STREAM-INF:BANDWIDTH=1,AUDIO=\"a\"\nv.m3u8\n",
        );
        assert_eq!(muxed.sound, None);
        assert_eq!(
            read("#EXT-X-STREAM-INF:BANDWIDTH=1,CODECS=\"mp4a.40.2\"\nx\n").unwrap_err(),
            Reason::Unsupported
        );
    }

    #[test]
    fn identified_original_precedes_default_and_missing_groups_are_not_muxed() {
        let selected = choice(
            "#EXT-X-MEDIA:TYPE=AUDIO,GROUP-ID=g,DEFAULT=YES,URI=default.m3u8\n\
             #EXT-X-MEDIA:TYPE=AUDIO,GROUP-ID=g,ORIGINAL=YES,URI=original.m3u8\n\
             #EXT-X-STREAM-INF:BANDWIDTH=2,AUDIO=g\nv.m3u8\n",
        );
        assert_eq!(selected.sound, base().join("original.m3u8"));
        assert_eq!(
            read("#EXT-X-STREAM-INF:BANDWIDTH=1,AUDIO=missing\nx\n").unwrap_err(),
            Reason::Unsupported
        );
    }

    #[test]
    fn condensed_segments_are_expanded() {
        let media = list(
            "#YT-EXT-CONDENSED-URL:BASE-URI=\"https://r.test/play/id/x\",PARAMS=\"begin,len,sq\",PREFIX=\"s/\"\n\
             #EXTINF:5,\ns/0/5000/1/file/seg.ts\n#EXTINF:5,\nhttps://r.test/whole.ts\n#EXT-X-ENDLIST\n",
        )
        .unwrap();
        let urls: Vec<_> = media
            .segments
            .iter()
            .map(|s| s.resource.target.to_string())
            .collect();
        assert_eq!(
            urls,
            [
                "https://r.test/play/id/x/begin/0/len/5000/sq/1/file/seg.ts",
                "https://r.test/whole.ts"
            ]
        );
        for tag in [
            "BASE-URI=\"\",PARAMS=\"a\",PREFIX=\"s/\"",
            "PARAMS=\"a\",PREFIX=\"s/\"",
            "BASE-URI=\"https://r.test/",
        ] {
            let body = format!("#YT-EXT-CONDENSED-URL:{tag}\n#EXTINF:1,\ns/1\n#EXT-X-ENDLIST\n");
            assert_eq!(list(&body).unwrap_err(), Reason::Unsupported, "{tag}");
        }
    }
}
