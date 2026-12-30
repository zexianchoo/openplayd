use std::{
    ffi::OsString,
    net::{Ipv4Addr, SocketAddr, SocketAddrV4},
};

pub mod audio;
pub mod startup;

pub enum Capabilities {
    OptionsOnly,
}

pub struct Config {
    pub endpoint: Endpoint,
    pub capabilities: Capabilities,
}

pub enum Endpoint {
    Loopback(SocketAddrV4),
    #[cfg(feature = "discovery")]
    Advertised(SocketAddr),
}

impl Config {
    pub fn parse(mut args: impl Iterator<Item = OsString>) -> Result<Self, ()> {
        let local = |port| Endpoint::Loopback(SocketAddrV4::new(Ipv4Addr::LOCALHOST, port));
        let endpoint = match args.next() {
            None => local(7000),
            Some(flag) if flag == "--port" => {
                let value = args.next().ok_or(())?;
                let digits = value.to_str().ok_or(())?;
                if digits.len() > 5 || !digits.bytes().all(|b| b.is_ascii_digit()) {
                    return Err(());
                }
                local(digits.parse().map_err(|_| ())?)
            }
            #[cfg(feature = "discovery")]
            Some(flag) if flag == "--advertise" || flag == "--bind" => {
                let second = args.next().ok_or(())?;
                let third = args.next().ok_or(())?;
                let value = if flag == "--advertise" && second == "--bind" {
                    third
                } else if flag == "--bind" && third == "--advertise" {
                    second
                } else {
                    return Err(());
                };
                Endpoint::Advertised(value.to_str().ok_or(())?.parse().map_err(|_| ())?)
            }
            Some(_) => return Err(()),
        };
        if args.next().is_some() {
            return Err(());
        }
        Ok(Self {
            endpoint,
            capabilities: Capabilities::OptionsOnly,
        })
    }
}

/// Parse after --persistent and before route-specific options. Never steal a
/// sound device, export path or other value from later in the command.
pub fn native_name(args: &mut Vec<OsString>) -> Result<Option<String>, ()> {
    if args.iter().skip(1).any(|arg| arg == "--name") {
        return Err(());
    }
    if args.first().is_none_or(|arg| arg != "--name") {
        return Ok(None);
    }
    let name = args
        .get(1)
        .and_then(|arg| arg.to_str())
        .ok_or(())?
        .to_owned();
    args.drain(..2);
    Ok(Some(name))
}

/// Arguments after the native mode and identity options: exactly `--bind IP:PORT`. Kept out of
/// `Config` so no probe or plain discovery invocation can select native mode.
pub fn native_address(mut args: impl Iterator<Item = OsString>) -> Result<SocketAddr, ()> {
    match (args.next(), args.next(), args.next()) {
        (Some(flag), Some(value), None) if flag == "--bind" => {
            value.to_str().ok_or(())?.parse().map_err(|_| ())
        }
        _ => Err(()),
    }
}

pub use openplayd::output::routing::Sound;

/// As [`media_options`], after a leading `--mirror`. An optional `--direct` right
/// after the address also accepts videos by URL.
pub fn mirror_options(
    args: impl Iterator<Item = OsString>,
) -> Result<(SocketAddr, bool, Sound), ()> {
    let mut args: Vec<_> = args.collect();
    let direct = args.get(2).is_some_and(|flag| flag == "--direct");
    if direct {
        args.remove(2);
    }
    let (address, sound) = media_options(args.into_iter())?;
    Ok((address, direct, sound))
}

/// As [`native_address`], then an optional `--sound` or `--sound DEVICE`.
pub fn media_options(args: impl Iterator<Item = OsString>) -> Result<(SocketAddr, Sound), ()> {
    let mut args: Vec<_> = args.collect();
    // `--bind IP:PORT` comes first, so its value is never taken for the flag.
    let sound = match args.get(2) {
        Some(flag) if flag == "--sound" => match args.split_off(2).as_slice() {
            [_] => Sound::Default,
            [_, name] if !name.is_empty() && !name.as_encoded_bytes().starts_with(b"-") => {
                Sound::Device(name.clone())
            }
            _ => return Err(()),
        },
        _ => Sound::Off,
    };
    Ok((native_address(args.into_iter())?, sound))
}

/// Native output policies never apply to pairing-only or probe modes.
#[cfg(all(feature = "discovery", feature = "mirroring"))]
#[derive(Default)]
pub struct OutputPolicy {
    pub desktop: openplayd::session::desktop::DesktopPolicy,
    pub explicit_inhibition: bool,
    pub ownership: openplayd::session::ownership::Ownership,
    pub feedback: Option<openplayd::session::feedback::FeedbackTimeout>,
}

#[cfg(all(feature = "discovery", feature = "mirroring"))]
pub fn output_policy(args: &mut Vec<OsString>) -> Result<OutputPolicy, ()> {
    use openplayd::session::desktop::Inhibition;
    use openplayd::session::ownership::Ownership;
    let mut policy = OutputPolicy::default();
    let mut reset_pixels = false;
    let mut i = 2;
    while i < args.len() {
        match args[i].to_str() {
            Some("--takeover") if policy.ownership == Ownership::Hold => {
                policy.ownership = Ownership::Takeover;
                args.remove(i);
            }
            Some("--reset") if policy.feedback.is_none() => {
                let seconds = args.get(i + 1).and_then(|s| s.to_str()).ok_or(())?;
                if seconds.len() > 10 || !seconds.bytes().all(|b| b.is_ascii_digit()) {
                    return Err(());
                }
                policy.feedback = Some(openplayd::session::feedback::FeedbackTimeout(
                    seconds.parse().map_err(|_| ())?,
                ));
                args.drain(i..=i + 1);
            }
            Some("--retain-window") if !policy.desktop.retain => {
                policy.desktop.retain = true;
                args.remove(i);
            }
            Some("--freeze-offline" | "--no-freeze") if !reset_pixels => {
                reset_pixels = true;
                policy.desktop.freeze_offline = args.remove(i) == "--freeze-offline";
            }
            Some("--screensaver") if !policy.explicit_inhibition => {
                policy.explicit_inhibition = true;
                policy.desktop.inhibition = match args.get(i + 1).and_then(|s| s.to_str()) {
                    Some("0") => Inhibition::Disabled,
                    Some("1") => Inhibition::Video,
                    Some("2") => Inhibition::Receiver,
                    _ => return Err(()),
                };
                args.drain(i..=i + 1);
            }
            Some(
                "--takeover" | "--reset" | "--freeze-offline" | "--no-freeze" | "--retain-window"
                | "--screensaver",
            ) => return Err(()),
            _ => i += 1,
        }
    }
    Ok(policy)
}

/// Extract only playback switches. The original parser still validates the
/// mode, bind address, sound device and ordering of all remaining arguments.
#[cfg(feature = "direct")]
pub fn playback_options(
    args: &mut Vec<OsString>,
    direct: bool,
    language: Option<&str>,
) -> Result<openplayd::direct::Hls, ()> {
    use openplayd::direct::{Hls, HlsPlayer};
    let mut player = None;
    let mut aes128 = false;
    let mut tags = None;
    let mut i = 2;
    while i < args.len() {
        match args[i].to_str() {
            Some("--lang") if tags.is_none() && direct => {
                tags = Some(
                    args.get(i + 1)
                        .and_then(|v| v.to_str())
                        .ok_or(())?
                        .to_owned(),
                );
            }
            Some("--hls-player") if player.is_none() && direct => {
                player = Some(match args.get(i + 1).and_then(|v| v.to_str()) {
                    Some("native") => HlsPlayer::Native,
                    Some("playbin2") => HlsPlayer::Playbin2,
                    Some("playbin3") => HlsPlayer::Playbin3,
                    _ => return Err(()),
                });
            }
            Some("--hls-aes128") if direct && !aes128 => {
                aes128 = true;
                args.remove(i);
                continue;
            }
            Some("--hls-player" | "--lang" | "--hls-aes128") => return Err(()),
            _ => {
                i += 1;
                continue;
            }
        }
        args.drain(i..=i + 1);
    }
    let player = player.unwrap_or_default();
    let configure = |hls: Hls| if aes128 { hls.with_aes128() } else { hls };
    if let Some(tags) = tags {
        return Hls::new(player, &tags).map(configure).map_err(|_| ());
    }
    // Invalid or unrelated locale settings must not disable a receiver.
    if direct && let Some(value) = language.filter(|s| s.len() <= 527) {
        let tags = value
            .split(':')
            .map(|s| {
                s.split(['.', '@'])
                    .next()
                    .unwrap_or_default()
                    .replace('_', "-")
            })
            .collect::<Vec<_>>()
            .join(":");
        if let Ok(hls) = Hls::new(player, &tags) {
            return Ok(configure(hls));
        }
    }
    Hls::new(player, "original").map(configure).map_err(|_| ())
}

#[cfg(test)]
mod tests {
    #[cfg(feature = "direct")]
    #[test]
    fn explicit_hls_beats_environment_and_refuses_unavailable_players() {
        use openplayd::direct::{Hls, HlsPlayer};
        let parse = |options: &str, direct| {
            let mut args = vec![OsString::from("--bind"), OsString::from("127.0.0.1:0")];
            args.extend(options.split_whitespace().map(OsString::from));
            let hls = playback_options(&mut args, direct, Some("de_DE.UTF-8"))?;
            media_options(args.into_iter())?;
            Ok::<_, ()>(hls)
        };
        for (flags, tags) in [
            ("--sound", "de-DE"),
            ("--lang original", "original"),
            ("--hls-player native --sound --lang fr:es:en", "fr:es:en"),
        ] {
            assert_eq!(
                parse(flags, true).unwrap(),
                Hls::new(HlsPlayer::Native, tags).unwrap()
            );
        }
        for bad in [
            "--lang",
            "--lang es --lang en",
            "--lang :::",
            "--hls-player playbin3",
            "--hls-player playbin2",
            "--hls-player ffplay",
        ] {
            assert!(parse(bad, true).is_err());
        }
        assert!(parse("--lang original", false).is_err());
        assert!(parse("--hls-aes128", false).is_err());
        assert!(parse("--hls-aes128 --hls-aes128", true).is_err());
        for (options, tags) in [
            ("--hls-aes128", "de-DE"),
            ("--lang fr --hls-aes128 --sound", "fr"),
        ] {
            assert_eq!(
                parse(options, true).unwrap(),
                Hls::new(HlsPlayer::Native, tags).unwrap().with_aes128()
            );
        }
    }

    use super::*;

    #[cfg(all(feature = "discovery", feature = "mirroring"))]
    #[test]
    fn takeover_is_explicit_and_not_repeatable() {
        use openplayd::session::ownership::Ownership;
        let mut args = vec![OsString::from("--bind"), OsString::from("127.0.0.1:0")];
        assert_eq!(output_policy(&mut args).unwrap().ownership, Ownership::Hold);
        args.push("--takeover".into());
        assert_eq!(
            output_policy(&mut args).unwrap().ownership,
            Ownership::Takeover
        );
        args.extend([OsString::from("--takeover"), OsString::from("--takeover")]);
        assert!(output_policy(&mut args).is_err());
    }

    #[cfg(all(feature = "discovery", feature = "mirroring"))]
    #[test]
    fn reset_accepts_bounded_unsigned_seconds_once() {
        use openplayd::session::feedback::FeedbackTimeout;
        let parse = |tail: &str| {
            let mut args = vec![OsString::from("--bind"), OsString::from("127.0.0.1:0")];
            args.extend(tail.split_whitespace().map(OsString::from));
            output_policy(&mut args).map(|p| p.feedback)
        };
        assert_eq!(parse(""), Ok(None));
        for seconds in [0, 1, 15] {
            assert_eq!(
                parse(&format!("--reset {seconds} --takeover")),
                Ok(Some(FeedbackTimeout(seconds)))
            );
        }
        for bad in [
            "--reset",
            "--reset 0 --reset 1",
            "--reset +1",
            "--reset 4294967296",
            "--reset -2",
        ] {
            assert!(parse(bad).is_err());
        }
    }

    #[cfg(all(feature = "discovery", feature = "mirroring"))]
    #[test]
    fn desktop_requests_are_separate_and_unambiguous() {
        use openplayd::session::desktop::Inhibition;
        let parse = |tail: &str| {
            let mut args = vec![OsString::from("--bind"), OsString::from("127.0.0.1:0")];
            args.extend(tail.split_whitespace().map(OsString::from));
            output_policy(&mut args)
        };
        let p = parse("--retain-window --no-freeze --screensaver 1").unwrap();
        assert!(p.desktop.retain && !p.desktop.freeze_offline && p.explicit_inhibition);
        assert_eq!(p.desktop.inhibition, Inhibition::Video);
        assert!(parse("--freeze-offline --no-freeze").is_err());
        assert!(parse("--screensaver 3").is_err());
    }

    fn parse(args: &[&str]) -> Result<Endpoint, ()> {
        Config::parse(args.iter().map(OsString::from)).map(|config| config.endpoint)
    }

    #[test]
    fn port_alone_is_always_loopback() {
        assert!(
            matches!(parse(&[]), Ok(Endpoint::Loopback(addr)) if addr.to_string() == "127.0.0.1:7000")
        );
        for port in [0, 1, 7001, 65535] {
            assert!(matches!(parse(&["--port", &port.to_string()]),
                Ok(Endpoint::Loopback(addr)) if addr == SocketAddrV4::new(Ipv4Addr::LOCALHOST, port)));
        }
    }

    #[test]
    fn discovery_is_an_exclusive_explicit_pair() {
        let addr = "192.0.2.5:0";
        for args in [
            ["--advertise", "--bind", addr],
            ["--bind", addr, "--advertise"],
        ] {
            #[cfg(feature = "discovery")]
            assert!(
                matches!(parse(&args), Ok(Endpoint::Advertised(socket)) if socket.to_string() == addr)
            );
            #[cfg(not(feature = "discovery"))]
            assert!(parse(&args).is_err());
        }
        for args in [
            &["--bind", addr][..],
            &["--advertise", "--bind"],
            &["--advertise", "--bind", "example.invalid:0"],
            &["--advertise", "--bind", addr, "--advertise"],
            &["--advertise", "--bind", addr, "--bind", addr],
            &["--advertise", "--bind", addr, "--port", "0"],
            &["--port", "0", "--advertise", "--bind", addr],
        ] {
            assert!(parse(args).is_err());
        }
    }

    #[test]
    fn native_mode_needs_exactly_one_numeric_address() {
        let native = |args: &[&str]| native_address(args.iter().map(OsString::from));
        for addr in ["192.0.2.5:0", "[2001:db8::1]:7000"] {
            assert_eq!(native(&["--bind", addr]), Ok(addr.parse().unwrap()));
        }
        for args in [
            &[][..],
            &["--bind"],
            &["192.0.2.5:0"],
            &["--bind", "192.0.2.5"],
            &["--bind", "example.invalid:0"],
            &["--port", "7000"],
            &["--bind", "192.0.2.5:0", "--advertise"],
            &["--bind", "192.0.2.5:0", "--bind", "192.0.2.5:0"],
        ] {
            assert!(native(args).is_err());
        }
    }

    #[test]
    fn mirrored_sound_needs_its_own_flag() {
        let mirror = |args: &[&str]| mirror_options(args.iter().map(OsString::from));
        let addr = "192.0.2.5:0";
        let parsed = addr.parse().unwrap();
        assert_eq!(mirror(&["--bind", addr]), Ok((parsed, false, Sound::Off)));
        assert_eq!(
            mirror(&["--bind", addr, "--sound"]),
            Ok((parsed, false, Sound::Default))
        );
        let name = "Speakers (Realtek(R) Audio)";
        assert_eq!(
            mirror(&["--bind", addr, "--sound", name]),
            Ok((parsed, false, Sound::Device(name.into())))
        );
        for args in [
            &["--sound"][..],
            &["--bind", "--sound"],
            &["--sound", "--bind", addr],
            &["--bind", addr, "--sound", "--sound"],
            &["--bind", addr, "--sound", ""],
            &["--bind", addr, "--sound", "-1"],
            &["--bind", addr, "--sound", "Built-in", "Output"],
            &["--bind", addr, "Built-in"],
        ] {
            assert!(mirror(args).is_err());
        }
        let native = ["--bind", addr, "--sound"].map(OsString::from);
        assert!(native_address(native.into_iter()).is_err());
    }

    #[test]
    fn direct_playback_needs_its_own_flag() {
        let addr = "192.0.2.5:0";
        let parsed = addr.parse().unwrap();
        let mirror = |args: &[&str]| mirror_options(args.iter().map(OsString::from));
        let direct = |args: &[&str]| media_options(args.iter().map(OsString::from));
        assert_eq!(
            mirror(&["--bind", addr, "--direct", "--sound"]),
            Ok((parsed, true, Sound::Default))
        );
        assert_eq!(
            mirror(&["--bind", addr, "--direct"]),
            Ok((parsed, true, Sound::Off))
        );
        assert_eq!(
            direct(&["--bind", addr, "--sound", "Desk"]),
            Ok((parsed, Sound::Device("Desk".into())))
        );
        for args in [
            &["--bind", addr, "--direct", "--direct"][..],
            &["--bind", addr, "--sound", "--direct"],
            &["--bind", addr, "--sound", "Desk", "--direct"],
            &["--direct", "--bind", addr],
        ] {
            assert!(mirror(args).is_err());
        }
        assert!(direct(&["--bind", addr, "--direct"]).is_err());
    }

    #[test]
    fn probe_and_plain_discovery_never_imply_native_mode() {
        for args in [
            &["--native"][..],
            &["--native", "--bind", "192.0.2.5:0"],
            &["--bind", "192.0.2.5:0", "--native"],
            &["--advertise", "--bind", "192.0.2.5:0", "--native"],
            &["--port", "0", "--native"],
            &["--mirror", "--bind", "192.0.2.5:0"],
            &["--bind", "192.0.2.5:0", "--mirror"],
            &["--direct", "--bind", "192.0.2.5:0"],
            &["--bind", "192.0.2.5:0", "--direct"],
        ] {
            assert!(parse(args).is_err());
        }
    }

    #[test]
    fn rejects_ambiguous_or_unsupported_arguments() {
        for args in [
            &["--port"][..],
            &["--port", ""],
            &["--port", "+1"],
            &["--port", "-1"],
            &["--port", "65536"],
            &["--port", "000001"],
            &["--port", "1234 "],
            &["--port", "0", "--port", "1"],
            &["-p", "1234"],
            &["--bind", "0.0.0.0"],
            &["--advertise"],
        ] {
            assert!(parse(args).is_err());
        }
    }

    #[cfg(unix)]
    #[test]
    fn non_unicode_input_is_an_error() {
        use std::os::unix::ffi::OsStringExt;
        let args = [OsString::from("--port"), OsString::from_vec(vec![0xff])];
        assert!(Config::parse(args.into_iter()).is_err());
    }
}

use openplayd::output::video::Profile;

/// Strip only video flags. The ordinary parser still checks order and mode.
#[derive(Default)]
pub struct VideoOptions {
    pub mirror: Option<Profile>,
    pub direct: Option<Profile>,
}

impl VideoOptions {
    pub fn take(args: impl Iterator<Item = OsString>) -> Result<(Self, Vec<OsString>), ()> {
        Self::split(args, false)
    }

    pub fn inspect(args: impl Iterator<Item = OsString>) -> Result<Self, ()> {
        let (video, rest) = Self::split(args, true)?;
        if !rest.is_empty() || (video.mirror.is_none() && video.direct.is_none()) {
            return Err(());
        }
        Ok(video)
    }

    fn split(
        mut args: impl Iterator<Item = OsString>,
        inspection: bool,
    ) -> Result<(Self, Vec<OsString>), ()> {
        let mut video = Self::default();
        let mut rest = Vec::new();
        while let Some(arg) = args.next() {
            let (slot, base) = match arg.to_str() {
                Some("--mirror-video") => (&mut video.mirror, Profile::MIRROR),
                Some("--direct-video") => (&mut video.direct, Profile::DIRECT),
                _ => {
                    rest.push(arg);
                    continue;
                }
            };
            if slot.is_some() || (!inspection && rest.len() < 2) {
                return Err(());
            }
            let value = args.next().ok_or(())?;
            *slot = Some(parse_profile(base, value.to_str().ok_or(())?)?);
        }
        Ok((video, rest))
    }

    pub fn check(&self, mirror: bool, direct: bool) -> Result<(), ()> {
        if (!mirror && self.mirror.is_some()) || (!direct && self.direct.is_some()) {
            return Err(());
        }
        Ok(())
    }
}

fn parse_profile(base: Profile, value: &str) -> Result<Profile, ()> {
    if value.len() > 256 {
        return Err(());
    }
    let mut request = base.target();
    let mut fields = value.split(',');
    let size = fields.next().ok_or(())?;
    let size = if let Some((size, fps)) = size.split_once(':') {
        request.fps = fps.parse().map_err(|_| ())?;
        size
    } else {
        size
    };
    let size = if let Some((size, hz)) = size.split_once('@') {
        request.refresh_hz = hz.parse().map_err(|_| ())?;
        size
    } else {
        size
    };
    let (width, height) = size.split_once('x').ok_or(())?;
    request.width = width.parse().map_err(|_| ())?;
    request.height = height.parse().map_err(|_| ())?;
    use openplayd::output::video::{
        Rotation, Route,
        renderer::{Decoder, Rgb},
    };
    let mut seen = std::collections::HashSet::new();
    for field in fields {
        let (key, arg) = field.split_once('=').unwrap_or((field, ""));
        if !seen.insert(key) {
            return Err(());
        }
        match field {
            "fullscreen" => request.fullscreen = true,
            "reports" => request.sender_reports = true,
            "display=default" => request.display = None,
            _ if key == "display" => request.display = Some(arg.parse().map_err(|_| ())?),
            "decoder=auto" => request.decoder = Decoder::Automatic,
            "decoder=software" => request.decoder = Decoder::Software,
            "decoder=v4l2" => request.decoder = Decoder::V4l2,
            "decoder=videotoolbox" => request.decoder = Decoder::VideoToolbox,
            "bt709" => request.color.bt709 = true,
            "rgb=full" => request.color.rgb = Rgb::Full,
            "rgb=off" => request.color.rgb = Rgb::Disabled,
            "rgb=default" => request.color.rgb = Rgb::Default,
            "hflip" => request.transform.horizontal = true,
            "vflip" => request.transform.vertical = true,
            "crop" => request.transform.crop = true,
            "rotate=90" => request.transform.rotation = Rotation::Clockwise,
            "rotate=180" => request.transform.rotation = Rotation::HalfTurn,
            "rotate=270" => request.transform.rotation = Rotation::CounterClockwise,
            _ if key == "delay" && base.route() == Route::Direct => {
                request.delay_ms = arg.parse().map_err(|_| ())?
            }
            "overscan" if !request.overscan => request.overscan = true,
            _ => return Err(()),
        }
    }
    request.resolve_player(base.route()).map_err(|_| ())
}

#[test]
fn route_scoped_video_flags() {
    let parse = |args: &str| VideoOptions::take(args.split_whitespace().map(OsString::from));
    let (video, rest) = parse("--bind 127.0.0.1:0 --direct --mirror-video 1280x720@60:24,overscan --direct-video 1920x1080 --sound").unwrap();
    assert!(video.check(true, true).is_ok());
    assert!(video.check(true, false).is_err());
    assert!(video.check(false, true).is_err());
    let settings = video.mirror.unwrap().target();
    assert_eq!(
        (settings.refresh_hz, settings.fps, settings.overscan),
        (60, 24, true)
    );
    assert_eq!(video.direct.unwrap().target().width, 1920);
    assert_eq!(mirror_options(rest.into_iter()).unwrap().2, Sound::Default);
    for hz in [120, 144, 240] {
        let (video, _) = parse(&format!(
            "--bind 127.0.0.1:0 --mirror-video 1280x720@{hz}:24"
        ))
        .unwrap();
        let profile = video.mirror.unwrap();
        assert_eq!(profile.target().refresh_hz, hz);
        assert_eq!(profile.target().fps, 24);
        assert_eq!(profile.selected_hz(), 60);
    }
    for bad in [
        "1280x720@241:24",
        "1280x720@144:144",
        "1280x720@256",
        "1280x720:256",
        "1280x720@24:30",
        "3840x2160",
        "1920x1080:60",
        "1x1",
        "640x360,hevc",
        "640x360,overscan,overscan",
        "640x360 --mirror-video 640x360",
    ] {
        assert!(parse(&format!("--bind 127.0.0.1:0 --mirror-video {bad}")).is_err());
    }
    for bad in [
        "overscan",
        "delay=501",
        "delay=-501",
        "rotate=90,rotate=180",
        "rotate=45",
    ] {
        assert!(parse(&format!("--bind 127.0.0.1:0 --direct-video 1280x720,{bad}")).is_err());
    }
    let (video, _) =
        parse("--bind 127.0.0.1:0 --direct-video 1280x720,delay=-40,hflip,rotate=90,crop").unwrap();
    let target = video.direct.unwrap().target();
    assert!(target.transform.horizontal && target.transform.crop);
    assert_eq!(target.delay_ms, -40);
}
