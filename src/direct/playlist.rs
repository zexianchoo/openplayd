//! Bounded parsing of finite, clear HLS playlists into checked targets.
//!
//! Nothing from the original text reaches the decoder, which only sees names
//! that the relay made up.
//!
//! The condensed segment lists of YouTube's app were learned from UxPlay
//! 026f9ba0a59d41002958e32f594c50d4be12c687, `lib/airplay_video.c`
//! (LGPL-2.1-or-later, Copyright (c) 2024 fduncanh). Rewritten for this parser
//! on 2026-12-26.
use super::{Hls, Reason, target::Target};
use std::{collections::HashMap, time::Duration};

pub const MAX_PLAYLIST: usize = 2 * 1024 * 1024;
const MAX_SEGMENTS: usize = 20_000;
/// Condensed lists repeat a long base in every segment.
const MAX_EXPANDED: usize = 64 * 1024 * 1024;
const MAX_VARIANTS: usize = 128;
const MAX_LENGTH: Duration = Duration::from_secs(24 * 3600);

/// Bytes to fetch: a whole resource, or `length` bytes from `offset`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Resource {
    pub target: Target,
    pub range: Option<(u64, u64)>,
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
    let mut lines = text
        .lines()
        .map(|line| line.trim_end_matches([' ', '\t', '\r']))
        .filter(|line| !line.is_empty());
    if lines.next() != Some("#EXTM3U") {
        return Err(Reason::Unsupported);
    }
    let lines: Vec<&str> = lines.collect();
    if lines.iter().any(|l| l.starts_with("#EXT-X-DEFINE:")) {
        return Err(Reason::Unsupported);
    }
    // Ahead of everything else, so protected content is named as such.
    for line in &lines {
        for tag in ["#EXT-X-KEY:", "#EXT-X-SESSION-KEY:"] {
            if let Some(list) = line.strip_prefix(tag)
                && attributes(list)?.get("METHOD") != Some(&"NONE")
            {
                return Err(Reason::Protected);
            }
        }
    }
    match lines.iter().any(|l| l.starts_with("#EXT-X-STREAM-INF:")) {
        true => master(&lines, base, height, hls).map(Playlist::Master),
        false => media(&lines, base).map(Playlist::Media),
    }
}

/// An attribute list. Quotes are removed from values.
fn attributes(list: &str) -> Result<HashMap<&str, &str>, Reason> {
    let mut out = HashMap::new();
    let mut rest = list;
    while !rest.is_empty() {
        let (name, after) = rest.split_once('=').ok_or(Reason::Unsupported)?;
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

fn media(lines: &[&str], base: &Target) -> Result<Media, Reason> {
    let mut out = Media::default();
    let mut condensed = None;
    let (mut duration, mut range, mut map, mut discontinuity) = (None, None, None, false);
    let (mut finished, mut expanded) = (false, 0);
    for line in lines {
        if let Some(value) = line.strip_prefix("#EXTINF:") {
            let value = value.split(',').next().unwrap_or_default();
            duration = Some(seconds(value)?);
        } else if let Some(value) = line.strip_prefix("#EXT-X-BYTERANGE:") {
            range = Some(value);
        } else if let Some(list) = line.strip_prefix("#EXT-X-MAP:") {
            let list = attributes(list)?;
            let uri = list.get("URI").ok_or(Reason::Unsupported)?;
            let target = base.join(uri).ok_or(Reason::Denied)?;
            let range = list
                .get("BYTERANGE")
                .map(|range| byte_range(range, &target, None))
                .transpose()?;
            let resource = Resource { target, range };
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
            let range = range
                .take()
                .map(|r| byte_range(r, &target, out.segments.last().map(|s| &s.resource)))
                .transpose()?;
            out.segments.push(Segment {
                resource: Resource { target, range },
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
