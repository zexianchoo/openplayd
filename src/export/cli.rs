//! Binary-only suffix. The existing mode parser still owns the entire prefix.
use super::Sound;
use openplayd::export::{Dacp, Exports, Options};
use std::{ffi::OsString, path::Path};

pub(super) fn split(args: &mut Vec<OsString>) -> Result<Option<Vec<OsString>>, ()> {
    let suffix = args
        .iter()
        .position(|a| a == "--export-owned-clear")
        .map(|i| args.split_off(i));
    if suffix.is_some() && args.last().is_some_and(|a| a == "--sound") {
        return Err(());
    }
    Ok(suffix)
}

pub(super) fn plan(
    suffix: Option<Vec<OsString>>,
    direct: bool,
    music: bool,
    sound: &Sound,
) -> Result<Option<Exports>, ()> {
    let Some(args) = suffix else { return Ok(None) };
    if direct {
        return Err(());
    }
    let path = Path::new(args.get(1).ok_or(())?);
    if path.as_os_str().as_encoded_bytes().starts_with(b"-") {
        return Err(());
    }
    let options = options(&args[2..])?;
    #[cfg(feature = "artwork")]
    if !music && (options.metadata.is_some() || options.artwork.is_some()) {
        return Err(());
    }
    if music
        && (options.video_dump.is_some() || options.video_rtp.is_some() || options.dacp.is_some())
    {
        return Err(());
    }
    if *sound == Sound::Off && (options.audio_dump.is_some() || options.audio_rtp.is_some()) {
        return Err(());
    }
    if options.audio_rtp.is_some() || options.video_rtp.is_some() {
        eprintln!("openplayd: RTP exposes clear media to the selected loopback listener");
    }
    Exports::new(path, options, |_| eprintln!("openplayd: export stopped"))
        .map(Some)
        .map_err(|_| ())
}
fn options(args: &[OsString]) -> Result<Options, ()> {
    let mut out = Options::default();
    let mut args = args
        .iter()
        .map(|s| s.to_str().ok_or(()))
        .collect::<Result<Vec<_>, _>>()?
        .into_iter()
        .peekable();
    while let Some(flag) = args.next() {
        match flag {
            #[cfg(feature = "artwork")]
            "-md" | "-ca" => {
                let target = if flag == "-md" {
                    &mut out.metadata
                } else {
                    &mut out.artwork
                };
                if target.is_some() {
                    return Err(());
                }
                *target = Some(args.next_if(|s| !s.starts_with('-')).ok_or(())?.into());
            }
            "-dacp" if out.dacp.is_none() => {
                out.dacp = Some(
                    args.next_if(|s| !s.starts_with('-'))
                        .map_or(Dacp::Home, |leaf| Dacp::File(leaf.into())),
                );
            }
            "-mp4" if out.recording.is_none() => {
                out.recording = Some(
                    args.next_if(|s| !s.starts_with('-'))
                        .unwrap_or("recording")
                        .into(),
                )
            }
            "-admp" | "-vdmp" => {
                let (dest, base) = if flag == "-admp" {
                    (&mut out.audio_dump, "audiodump")
                } else {
                    (&mut out.video_dump, "videodump")
                };
                if dest.is_some() {
                    return Err(());
                }
                let count = args
                    .next_if(|s| s.bytes().all(|b| b.is_ascii_digit()))
                    .map(str::parse)
                    .transpose()
                    .map_err(|_| ())?;
                *dest = Some((
                    args.next_if(|s| !s.starts_with('-')).unwrap_or(base).into(),
                    count,
                ));
            }
            "-artp" | "-vrtp" => {
                let dest = if flag == "-artp" {
                    &mut out.audio_rtp
                } else {
                    &mut out.video_rtp
                };
                if dest.is_some() {
                    return Err(());
                }
                let target = args.next().ok_or(())?.parse().map_err(|_| ())?;
                let pt = args.next().ok_or(())?.parse().map_err(|_| ())?;
                *dest = Some((target, pt));
            }
            _ => return Err(()),
        }
    }
    Ok(out)
}

#[cfg(feature = "artwork")]
pub(super) fn music_artwork(
    output: openplayd::music::Output,
    plan: Option<&Exports>,
    terminal: bool,
) -> openplayd::music::Output {
    use openplayd::{
        export::{Presentation, Source},
        output::now_playing::Terminal,
    };
    let tracks = plan.and_then(Exports::track_files);
    if !terminal && tracks.is_none() {
        return output;
    }
    output.with_artwork(move || {
        let terminal = if terminal {
            Terminal::open().ok()
        } else {
            None
        };
        let writer = tracks
            .as_ref()
            .and_then(|s| s.writer(Source::OwnedAudio(0)).ok());
        if terminal.is_none() && writer.is_none() {
            return Err(std::io::ErrorKind::Unsupported.into());
        }
        Ok(Presentation { terminal, writer })
    })
}

#[cfg(all(test, feature = "artwork"))]
#[test]
fn explicit_music_files_do_not_enable_terminal_display() {
    use std::{fs, os::unix::fs::DirBuilderExt};
    let path = std::env::temp_dir()
        .canonicalize()
        .unwrap()
        .join(format!("openplayd-music-options-{}", std::process::id()));
    fs::DirBuilder::new().mode(0o700).create(&path).unwrap();
    let args = [
        "--bind",
        "127.0.0.1:0",
        "--sound",
        "sink",
        "--export-owned-clear",
        path.to_str().unwrap(),
        "-ca",
        "cover",
        "-md",
        "track",
        "-mp4",
    ];
    let (_, Some(media)) =
        crate::Media::parse(false, true, args.into_iter().map(OsString::from)).unwrap()
    else {
        panic!()
    };
    assert!(!media.artwork);
    assert!(media.exports.unwrap().track_files().is_some());
    assert_eq!(fs::read_dir(&path).unwrap().count(), 0);
    fs::remove_dir(path).unwrap();
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn explicit_complete_suffix_only() {
        let parse =
            |s: &str| crate::Media::parse(true, false, s.split_whitespace().map(OsString::from));
        let prefix = "--bind 127.0.0.1:0";
        assert!(parse(prefix).is_ok());
        for invalid in [
            "-mp4",
            "--export-owned-clear",
            "--export-owned-clear . -admp",
            "--export-owned-clear . -vrtp 192.0.2.1:9000 96",
            "--direct --export-owned-clear . -vrtp 127.0.0.1:9000 96",
            "--sound --export-owned-clear . -artp 127.0.0.1:9000 96",
            "--export-owned-clear . -vrtp 127.0.0.1:9000 96 -vrtp 127.0.0.1:9001 97",
        ] {
            assert!(parse(&format!("{prefix} {invalid}")).is_err())
        }
        assert!(
            parse(&format!(
                "{prefix} --export-owned-clear . -vrtp 127.0.0.1:9000 96"
            ))
            .is_ok()
        );
        let o = options(
            &"-mp4 -vdmp 4 -admp 3 a"
                .split_whitespace()
                .map(OsString::from)
                .collect::<Vec<_>>(),
        )
        .unwrap();
        assert_eq!(o.recording.as_deref(), Some("recording"));
        assert_eq!(o.video_dump, Some(("videodump".into(), Some(4))));
        assert_eq!(o.audio_dump, Some(("a".into(), Some(3))))
    }
}
