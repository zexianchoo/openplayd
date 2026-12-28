//! Media-only flags following --bind IP:PORT [--direct] [--sound [DEVICE]].
use openplayd::output::{
    gain::Settings,
    routing::{Routing, Sync, Video},
};
use std::ffi::OsString;

#[derive(Debug, Default, PartialEq)]
pub struct Options {
    pub gain: Settings,
    pub routing: Routing,
    pub null_sound: bool,
    pub music_sync_set: bool,
    pub mirror_sync_set: bool,
}

impl Options {
    /// Leave the mode, address and device to the existing parser. Never scan
    /// through a positional value, an unknown option or an option terminator.
    pub fn parse(args: &mut Vec<OsString>) -> Result<Self, ()> {
        if args.first().is_none_or(|flag| flag != "--bind") || args.len() < 2 {
            return Err(());
        }
        let mut start = 2;
        if args.get(start).is_some_and(|flag| flag == "--direct") {
            start += 1;
        }
        let sound = args.get(start).is_some_and(|flag| flag == "--sound");
        if sound {
            start += 1;
            if args
                .get(start)
                .is_some_and(|arg| !arg.as_encoded_bytes().starts_with(b"-"))
            {
                start += 1;
            }
        }
        let mut tail = args[start..].iter();
        let mut initial = None;
        let mut ceiling = None;
        let mut range = None;
        let mut taper = false;
        let mut null_sound = false;
        let mut video = None;
        let mut latency = None;
        let mut music_sync = None;
        let mut mirror_sync = None;
        while let Some(flag) = tail.next() {
            match flag.to_str() {
                Some("--taper") if !taper => {
                    taper = true;
                    continue;
                }
                Some("--null-sound") if !sound && !null_sound => {
                    null_sound = true;
                    continue;
                }
                Some("--null-video") if video.is_none() => {
                    video = Some(Video::Null);
                    continue;
                }
                Some("--no-video") if video.is_none() => {
                    video = Some(Video::Suppressed);
                    continue;
                }
                _ => {}
            }
            let value = tail.next().and_then(|arg| arg.to_str()).ok_or(())?;
            match flag.to_str() {
                Some("--latency") if latency.is_none() => {
                    latency = Some(value.parse::<f64>().map_err(|_| ())?)
                }
                Some("--music-sync") if music_sync.is_none() => {
                    music_sync = Some(value.parse::<Sync>().map_err(|_| ())?)
                }
                Some("--mirror-sync") if mirror_sync.is_none() => {
                    mirror_sync = Some(value.parse::<Sync>().map_err(|_| ())?)
                }
                Some("--gain-db") if range.is_none() => {
                    let (low, high) = value.split_once(':').unwrap_or((value, "0"));
                    range = Some((low.parse().map_err(|_| ())?, high.parse().map_err(|_| ())?));
                }
                Some("--volume") if initial.is_none() => {
                    initial = Some(value.parse::<f64>().map_err(|_| ())?)
                }
                Some("--ceiling-db") if ceiling.is_none() => {
                    ceiling = Some(value.parse::<f64>().map_err(|_| ())?)
                }
                _ => return Err(()),
            }
        }
        if !sound
            && !null_sound
            && (initial.is_some()
                || ceiling.is_some()
                || range.is_some()
                || taper
                || music_sync.is_some()
                || mirror_sync.is_some()
                || latency.is_some()
                || video == Some(Video::Suppressed))
        {
            return Err(());
        }
        let (low, high) = range.unwrap_or((-30.0, 0.0));
        let gain = Settings::from_fraction(initial.unwrap_or(1.0), ceiling.unwrap_or(0.0))
            .and_then(|settings| settings.with_curve(low, high, taper))
            .map_err(|_| ())?;
        let mut routing = Routing::default();
        if let Some(seconds) = latency {
            routing = routing.with_latency(seconds).map_err(|_| ())?;
        }
        if let Some(video) = video {
            routing.video = video;
        }
        if let Some(sync) = mirror_sync {
            if routing.video == Video::Suppressed && sync != Sync::Off {
                return Err(());
            }
            routing.mirror = sync;
        }
        if let Some(sync) = music_sync {
            routing.music = sync;
        }
        args.truncate(start);
        Ok(Self {
            gain,
            routing,
            null_sound,
            music_sync_set: music_sync.is_some(),
            mirror_sync_set: mirror_sync.is_some(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use openplayd::output::gain::{Gain, MUTE};

    #[test]
    fn routing_flags_are_explicit_and_do_not_change_latency_into_sync() {
        let parse = |tail: &[&str]| {
            let mut args = vec![OsString::from("--bind"), "127.0.0.1:0".into()];
            args.extend(tail.iter().map(OsString::from));
            Options::parse(&mut args)
        };
        let selected = parse(&[
            "--sound",
            "fixture",
            "--latency",
            "0.5",
            "--mirror-sync",
            "-20",
        ])
        .unwrap();
        assert_eq!(selected.routing.latency_micros(), 500_000);
        assert_eq!(selected.routing.mirror_clock(), Sync::offset(-20).unwrap());
        let selected = parse(&["--null-video", "--null-sound", "--mirror-sync", "no"]).unwrap();
        assert!(selected.null_sound);
        assert_eq!(selected.routing.video, Video::Null);
        assert_eq!(selected.routing.mirror_clock(), Sync::Off);
        let suppressed = parse(&["--sound", "--no-video"]).unwrap();
        assert_eq!(suppressed.routing.video, Video::Suppressed);
        assert_eq!(suppressed.routing.mirror_clock(), Sync::Off);
        for tail in [
            &["--sound", "--latency", "10.1"][..],
            &["--sound", "--latency", "NaN"],
            &["--sound", "--mirror-sync", "1000"],
            &["--sound", "--mirror-sync", "-1000"],
            &["--sound", "--null-sound"],
            &["--null-video", "--no-video"],
            &["--no-video"],
            &["--sound", "--no-video", "--mirror-sync", "yes"],
        ] {
            assert!(parse(tail).is_err());
        }
    }

    #[test]
    fn routing_headless_media_needs_no_device() {
        let args = [
            "--bind",
            "127.0.0.1:0",
            "--null-sound",
            "--no-video",
            "--latency",
            "0.5",
        ];
        assert!(crate::Media::parse(true, false, args.into_iter().map(OsString::from)).is_ok());
    }

    #[test]
    fn gain_curve_cli_matches_memory_output() {
        let parse = |tail: &[&str]| {
            let mut args = vec![
                OsString::from("--bind"),
                "127.0.0.1:0".into(),
                "--sound".into(),
                "--volume".into(),
                "0.5".into(),
            ];
            args.extend(tail.iter().map(OsString::from));
            let options = Options::parse(&mut args)?;
            let mut pcm = 10_000i16.to_le_bytes();
            Gain::new(options.gain).apply(&mut pcm).unwrap();
            Ok::<_, ()>(i16::from_le_bytes(pcm))
        };
        assert_eq!(parse(&[]), Ok(1778));
        assert_eq!(parse(&["--taper"]), Ok(3162));
        assert_eq!(parse(&["--gain-db", "-40"]), Ok(1000));
        assert_eq!(
            parse(&["--gain-db", "-40:0", "--taper", "--ceiling-db", "-12"]),
            Ok(2512)
        );
        for bad in ["0:1", "-2:-2", "-1:-5", "-10:", "-5:0:1", "NaN", "-inf"] {
            assert!(parse(&["--gain-db", bad]).is_err());
        }
        assert!(parse(&["--taper", "--taper"]).is_err());
    }

    #[test]
    fn media_gain_flags_are_validated_before_startup() {
        let parse = |tail: &[&str]| {
            let mut args = vec![OsString::from("--bind"), "127.0.0.1:0".into()];
            args.extend(tail.iter().map(OsString::from));
            let options = Options::parse(&mut args)?;
            super::super::mirror_options(args.into_iter())?;
            Ok::<_, ()>(Gain::new(options.gain))
        };
        assert_eq!(
            parse(&["--sound", "--volume", "0"]).unwrap().sender_db(),
            MUTE
        );
        let gain = parse(&[
            "--direct",
            "--sound",
            "fixture",
            "--volume",
            "0.5",
            "--ceiling-db",
            "-18",
        ])
        .unwrap();
        assert_eq!((gain.sender_db(), gain.effective_db()), (-15.0, -18.0));
        for tail in [
            &["--volume", "1"][..],
            &["--sound", "--volume", "NaN"],
            &["--sound", "--volume", "1.1"],
            &["--sound", "--volume", "0", "--volume", "1"],
            &["--sound", "--ceiling-db", "1"],
            &["--sound", "--ceiling-db", "-inf"],
            &["--sound", "--ceiling-db"],
            &["--sound", "--", "--volume", "0"],
        ] {
            assert!(parse(tail).is_err());
        }
    }
}
