mod config;
mod diagnostics;
#[cfg(all(unix, feature = "discovery", feature = "mirroring"))]
#[path = "export/cli.rs"]
mod export_cli;
mod ingress;
#[path = "auth/cli.rs"]
mod trust_cli;

use config::{
    Capabilities, Config, Endpoint, Sound, media_options, mirror_options, native_address,
};
use diagnostics::Event;
use openplayd::receiver::{Error, Receiver, SessionOutcome};
use std::{env, io, net::SocketAddr, process::ExitCode, sync::mpsc, time::Duration};

fn main() -> ExitCode {
    let mut args = env::args_os().skip(1).peekable();
    let metrics = if args.peek().is_some_and(|a| a == "--metrics") {
        args.next();
        let Some(addr) = args
            .next()
            .and_then(|a| a.to_str()?.parse::<SocketAddr>().ok())
        else {
            diagnostics::stderr(Event::MetricsFailed);
            return ExitCode::FAILURE;
        };
        if matches!(addr, SocketAddr::V6(v) if v.scope_id() != 0)
            || args.peek().is_some_and(|a| {
                !matches!(
                    a.to_str(),
                    Some(
                        "--port"
                            | "--advertise"
                            | "--bind"
                            | "--native"
                            | "--mirror"
                            | "--music"
                            | "--direct"
                    )
                )
            })
        {
            diagnostics::stderr(Event::MetricsFailed);
            return ExitCode::FAILURE;
        }
        Some(addr)
    } else {
        None
    };
    let mode = args.peek().and_then(|arg| arg.to_str());
    if matches!(mode, Some("-h" | "--help" | "-v" | "--version")) {
        let help = matches!(mode, Some("-h" | "--help"));
        if args.nth(1).is_some() {
            diagnostics::stderr(Event::Usage);
            return ExitCode::FAILURE;
        }
        return match diagnostics::information(help) {
            Ok(()) => ExitCode::SUCCESS,
            Err(_) => ExitCode::FAILURE,
        };
    }
    if matches!(
        mode,
        Some("--list-pairings" | "--forget-pairing" | "--forget-all-pairings")
    ) {
        let request: Vec<_> = args.take(3).collect();
        if matches!(trust_cli::manage(&request), Some(Ok(()))) {
            return ExitCode::SUCCESS;
        }
        eprintln!("openplayd: pairing management failed");
        return ExitCode::FAILURE;
    }

    if mode == Some("--check-video") {
        use std::io::Write;
        let Ok(video) = config::VideoOptions::inspect(args.skip(1)) else {
            eprintln!("openplayd: invalid or unsupported video profile");
            return ExitCode::FAILURE;
        };
        let mut out = io::stdout().lock();
        for profile in [video.mirror, video.direct].into_iter().flatten() {
            let target = profile.target();
            if writeln!(
                out,
                "{:?} target {}x{} refresh={}Hz fps={} overscan={} transform={:?} delay={}ms decoder={:?} color={:?} fullscreen={} reports={} selected={}Hz confirmed=unknown fallback={}",
                profile.route(),
                target.width,
                target.height,
                target.refresh_hz,
                target.fps,
                target.overscan,
                target.transform,
                target.delay_ms, target.decoder, target.color, target.fullscreen, target.sender_reports,
                profile.selected_hz(), profile.selected_hz() != target.refresh_hz
            )
            .is_err()
            {
                return ExitCode::FAILURE;
            }
        }
        return ExitCode::SUCCESS;
    }
    if mode == Some("--hls") {
        args.next();
        if let (Some(path), None) = (args.next(), args.next())
            && openplayd::playback::write_hls(path.as_ref(), io::stdout().lock()).is_ok()
        {
            return ExitCode::SUCCESS;
        }
        eprintln!("openplayd: local HLS failed (usage: --hls PATH)");
        return ExitCode::FAILURE;
    }
    if mode == Some("--receiver") {
        return config::startup::run(args.skip(1));
    }
    if mode == Some("--receive") {
        return ingress::run(args.skip(1));
    }
    let result = if matches!(mode, Some("--native" | "--mirror" | "--direct" | "--music")) {
        let mode = mode.map(str::to_owned);
        let mut native_args: Vec<_> = args.skip(1).take(770).collect();
        let Ok(persistent) = trust_cli::persistent(&mut native_args) else {
            diagnostics::stderr(Event::NativeUsage);
            return ExitCode::FAILURE;
        };
        if native_args.len() > 768 || native_args.iter().any(|a| a == "--" || a == "--metrics") {
            diagnostics::stderr(Event::NativeUsage);
            return ExitCode::FAILURE;
        }
        let Ok(name) = config::native_name(&mut native_args) else {
            diagnostics::stderr(Event::NativeUsage);
            return ExitCode::FAILURE;
        };
        let args = native_args.into_iter();
        let options = match mode.as_deref() {
            Some("--mirror") => Media::parse(true, false, args).map_err(|()| Event::MirrorUsage),
            Some("--direct") => Media::parse(false, false, args).map_err(|()| Event::DirectUsage),
            Some("--music") => Media::parse(false, true, args).map_err(|()| Event::MusicUsage),
            _ => native_address(args)
                .map(|addr| (addr, None))
                .map_err(|()| Event::NativeUsage),
        };
        #[cfg(all(feature = "discovery", feature = "mirroring"))]
        if let Ok((_, Some(media))) = &options
            && (media.policy.desktop.retain
                || media.policy.desktop.freeze_offline
                || media.policy.explicit_inhibition)
        {
            diagnostics::stderr(Event::DesktopUnavailable);
            return ExitCode::FAILURE;
        }
        options.and_then(|(addr, media)| {
            run_native(addr, media, persistent, name, metrics, diagnostics::stderr)
        })
    } else {
        Config::parse(args)
            .map_err(|_| Event::Usage)
            .and_then(|config| run(config, metrics, diagnostics::stderr))
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(event) => {
            diagnostics::stderr(event);
            ExitCode::FAILURE
        }
    }
}

/// Install before binding. The callback never blocks on the accept loop or
/// touches the registration. Repeated Ctrl+C requests coalesce.
fn stop_signal() -> Result<mpsc::Receiver<()>, Event> {
    let (stop, stopped) = mpsc::sync_channel(1);
    ctrlc::set_handler(move || {
        let _ = stop.try_send(());
    })
    .map_err(|_| Event::SignalFailed)?;
    Ok(stopped)
}

/// Explicit native media choices. Music is standalone.
#[cfg_attr(
    not(all(feature = "discovery", feature = "mirroring")),
    expect(dead_code, reason = "refused in this build")
)]
struct Media {
    #[cfg(all(unix, feature = "discovery", feature = "mirroring"))]
    exports: Option<openplayd::export::Exports>,
    mirror: bool,
    direct: bool,
    music: bool,
    #[cfg(feature = "artwork")]
    artwork: bool,
    sound: Sound,
    audio: config::audio::Options,
    #[cfg(all(feature = "discovery", feature = "mirroring"))]
    policy: config::OutputPolicy,
    #[cfg(feature = "direct")]
    hls: openplayd::direct::Hls,
    video: config::VideoOptions,
}

impl Media {
    fn parse(
        mirror: bool,
        music: bool,
        args: impl Iterator<Item = std::ffi::OsString>,
    ) -> Result<(SocketAddr, Option<Self>), ()> {
        #[cfg(all(unix, feature = "discovery", feature = "mirroring"))]
        let (suffix, args) = {
            let mut args: Vec<_> = args.collect();
            (export_cli::split(&mut args)?, args.into_iter())
        };
        let (video, mut args) = config::VideoOptions::take(args)?;
        #[cfg(all(feature = "discovery", feature = "mirroring"))]
        let policy = config::output_policy(&mut args)?;
        #[cfg(feature = "direct")]
        let hls = {
            let direct = !music && (!mirror || args.get(2).is_some_and(|s| s == "--direct"));
            config::playback_options(&mut args, direct, env::var("LANGUAGE").ok().as_deref())?
        };
        #[cfg(feature = "artwork")]
        let artwork = music
            && args
                .last()
                .is_some_and(|arg| arg == "--artwork" || arg == "-ca");
        #[cfg(feature = "artwork")]
        if artwork {
            args.pop();
        }
        let audio = config::audio::Options::parse(&mut args)?;
        if (!music && audio.music_sync_set)
            || (music
                && (audio.routing.video != openplayd::output::routing::Video::Display
                    || audio.null_sound))
        {
            return Err(());
        }
        if !mirror && audio.mirror_sync_set {
            return Err(());
        }
        let (addr, direct, sound) = if mirror {
            mirror_options(args.into_iter())?
        } else {
            let (addr, sound) = media_options(args.into_iter())?;
            (addr, !music, sound)
        };
        video.check(mirror, direct)?;
        if audio.routing.video != openplayd::output::routing::Video::Display
            && [video.mirror, video.direct]
                .into_iter()
                .flatten()
                .any(|profile| profile.target().fullscreen)
        {
            return Err(());
        }
        let sound = if audio.null_sound { Sound::Null } else { sound };
        if music && sound == Sound::Off {
            return Err(());
        }
        Ok((
            addr,
            Some(Self {
                #[cfg(all(unix, feature = "discovery", feature = "mirroring"))]
                exports: export_cli::plan(suffix, direct, music, &sound)?,
                music,
                #[cfg(feature = "artwork")]
                artwork,
                mirror,
                direct,
                sound,
                audio,
                video,
                #[cfg(all(feature = "discovery", feature = "mirroring"))]
                policy,
                #[cfg(feature = "direct")]
                hls,
            }),
        ))
    }
}

#[cfg(not(all(feature = "discovery", feature = "mirroring")))]
impl Media {
    fn unavailable(&self) -> Event {
        if self.music {
            return Event::MusicUnavailable;
        }
        match self.direct {
            true => Event::DirectUnavailable,
            false => Event::MirrorUnavailable,
        }
    }
}

#[cfg(not(all(feature = "discovery", feature = "pairing")))]
fn run_native(
    _: SocketAddr,
    media: Option<Media>,
    _: bool,
    _: Option<String>,
    _: Option<SocketAddr>,
    _: fn(Event),
) -> Result<(), Event> {
    Err(media.map_or(Event::NativeUnavailable, |media| media.unavailable()))
}

#[cfg(all(feature = "discovery", feature = "pairing"))]
fn run_native(
    addr: SocketAddr,
    media: Option<Media>,
    persistent: bool,
    name: Option<String>,
    metrics: Option<SocketAddr>,
    log: fn(Event),
) -> Result<(), Event> {
    use openplayd::native;
    use std::io::{IsTerminal, Write};

    let mut receiver = native::Receiver::new(|pin| {
        let _ = writeln!(io::stdout(), "Pairing PIN: {pin}");
    })
    .with_pin_events(|event| diagnostics::stderr(Event::Pairing(event)));
    if let Some(name) = name {
        receiver = receiver.with_name(&name).map_err(|_| Event::NativeUsage)?;
    }
    // The PIN is for a person at this terminal. Never let it reach a log file.
    if !io::stdout().is_terminal() {
        return Err(Event::NeedsTerminal);
    }
    let stopped = stop_signal()?;
    let receiver = if persistent {
        trust_cli::enable(receiver).map_err(|_| Event::NativeUnavailable)?
    } else {
        receiver
    };
    let receiver = match media {
        Some(media) => with_players(receiver, media, log)?,
        None => receiver,
    };
    let host = Receiver::advertised(addr).map_err(|_| Event::DiscoveryFailed)?;
    serve(host.with_native(receiver), metrics, log, stopped)
}

#[cfg(all(feature = "discovery", feature = "mirroring"))]
fn with_players(
    receiver: openplayd::native::Receiver,
    media: Media,
    #[cfg_attr(not(feature = "direct"), expect(unused_variables))] log: fn(Event),
) -> Result<openplayd::native::Receiver, Event> {
    use openplayd::{
        mirror::{OpenOutput, Output, Outputs},
        output::{player::Player, video::Profile},
    };
    use std::io::ErrorKind;

    #[cfg(not(feature = "direct"))]
    if media.direct {
        return Err(Event::DirectUnavailable);
    }
    if media.video.mirror.is_some() || media.video.direct.is_some() {
        receiver.observe_video(|report| {
            use std::io::Write;
            let _ = writeln!(io::stderr().lock(),
                "video: {:?} refresh={:?} target_fps={} local={:?} observed_fps={:?} sender_fps={:?} input_fps={:?} codec={:?} decoder={:?} decoded={:?}",
                report.profile.route(), report.refresh, report.profile.target().fps,
                report.local, report.observed_fps, report.sender_fps,
                report.input_fps, report.codec, report.decoder, report.decoded);
        });
    }
    let mut receiver = receiver.with_ownership(media.policy.ownership);
    if let Some(timeout) = media.policy.feedback {
        receiver = receiver.with_feedback_timeout(timeout);
    }
    let routing = media.audio.routing;
    let receiver = receiver.with_gain(media.audio.gain).with_routing(routing);
    let physical = routing.video == openplayd::output::routing::Video::Display
        || matches!(media.sound, Sound::Default | Sound::Device(_));
    let player = physical
        .then(|| Player::find("ffplay"))
        .transpose()
        .map_err(|_| Event::PlayerMissing)?;
    let display = if routing.video == openplayd::output::routing::Video::Display {
        player.as_ref()
    } else {
        None
    };
    if let (Some(player), Some(profile)) = (display, media.video.mirror) {
        player.check_video(profile).map_err(Event::VideoStage)?;
    }
    #[cfg(feature = "direct")]
    if let Some(profile) = media.video.direct {
        if let Some(player) = display {
            player
                .check_picture_player(profile)
                .map_err(Event::VideoStage)?;
        }
        Player::find("ffmpeg")
            .map_err(|_| Event::DecoderMissing)?
            .check_video(profile)
            .map_err(Event::VideoStage)?;
    }
    let checked = |e: io::Error| match e.kind() {
        ErrorKind::Unsupported => Event::SoundNotSelectable,
        ErrorKind::NotFound => Event::SoundUnavailable,
        _ => Event::SoundCheckFailed,
    };
    if media.music {
        let device = match media.sound {
            Sound::Default => None,
            Sound::Device(name) => Some(name),
            Sound::Off | Sound::Null => return Err(Event::MusicUsage),
        };
        let output =
            openplayd::music::Output::player(player.as_ref().ok_or(Event::PlayerMissing)?, device);
        #[cfg(all(unix, feature = "artwork"))]
        let output = export_cli::music_artwork(output, media.exports.as_ref(), media.artwork);
        #[cfg(unix)]
        let output = match media.exports {
            Some(plan) => plan.music(output),
            None => output,
        };
        #[cfg(all(not(unix), feature = "artwork"))]
        let output = if media.artwork {
            output.with_artwork(openplayd::output::now_playing::Terminal::open)
        } else {
            output
        };
        return receiver.with_music(output).map_err(checked);
    }
    let opens =
        |player: Player| -> OpenOutput { Box::new(move || Ok(Box::new(player.open()?) as Output)) };
    let sound = media
        .sound
        .select(|device| {
            let player = player
                .as_ref()
                .ok_or(ErrorKind::NotFound)?
                .for_sound(device.map(Into::into));
            player.check_sound()?;
            Ok(opens(player))
        })
        .map_err(|e| match e.kind() {
            ErrorKind::Unsupported => Event::SoundNotSelectable,
            ErrorKind::NotFound => Event::SoundUnavailable,
            _ => Event::SoundCheckFailed,
        })?
        .map(std::sync::Arc::new);
    let sound = || {
        sound
            .clone()
            .map(|open| Box::new(move || open()) as OpenOutput)
    };
    // Never substitute a real display if the headless route is lost.
    let video = |player: Option<Player>| -> OpenOutput {
        player
            .map(opens)
            .unwrap_or_else(|| Box::new(|| Err(ErrorKind::Unsupported.into())))
    };
    #[cfg(feature = "direct")]
    let receiver = if media.direct {
        use openplayd::direct::{self, Policy};

        // Running it is the same check for any program of FFmpeg.
        if media.video.direct.is_none() {
            Player::find("ffmpeg").map_err(|_| Event::DecoderMissing)?;
        }
        let picture = media
            .video
            .direct
            .unwrap_or(Profile::DIRECT)
            .picture()
            .map_err(|_| Event::DirectUsage)?;
        let window = display
            .map(|player| {
                let window = player.for_pictures(picture);
                match media.video.direct {
                    Some(profile) => window.with_profile(profile).map_err(|_| Event::DirectUsage),
                    None => Ok(window),
                }
            })
            .transpose()?;
        let outputs = direct::Outputs {
            decoder: "ffmpeg".into(),
            picture,
            video: video(window),
            sound: sound(),
            policy: Policy::public(),
            notice: Box::new(move |notice| log(Event::Playback(notice))),
        };
        match media.video.direct {
            Some(profile) => receiver
                .with_direct_hls_profile(outputs, media.hls, profile)
                .map_err(|_| Event::DirectUsage)?,
            None => receiver.with_direct_hls(outputs, media.hls),
        }
    } else {
        receiver
    };
    if !media.mirror {
        return Ok(receiver);
    }
    #[cfg(unix)]
    let receiver = match media.exports {
        Some(plan) => receiver.with_exports(plan),
        None => receiver,
    };
    let window = match (
        player.filter(|_| routing.video == openplayd::output::routing::Video::Display),
        media.video.mirror,
    ) {
        (Some(player), Some(profile)) => Some(
            player
                .with_profile(profile)
                .map_err(|_| Event::MirrorUsage)?,
        ),
        (player, _) => player,
    };
    receiver
        .with_mirror_profile(
            Outputs {
                sound: sound(),
                video: video(window),
            },
            media.video.mirror.unwrap_or(Profile::MIRROR),
        )
        .map_err(|_| Event::MirrorUsage)
}

#[cfg(all(feature = "discovery", feature = "pairing", not(feature = "mirroring")))]
fn with_players(
    _: openplayd::native::Receiver,
    media: Media,
    _: fn(Event),
) -> Result<openplayd::native::Receiver, Event> {
    Err(media.unavailable())
}

fn run(config: Config, metrics: Option<SocketAddr>, log: fn(Event)) -> Result<(), Event> {
    let stopped = stop_signal()?;
    let Capabilities::OptionsOnly = config.capabilities;
    let host = match config.endpoint {
        Endpoint::Loopback(addr) => Receiver::loopback(addr.into()).map_err(|_| Event::Usage)?,
        #[cfg(feature = "discovery")]
        Endpoint::Advertised(addr) => {
            Receiver::advertised(addr).map_err(|_| Event::DiscoveryFailed)?
        }
    };
    serve(host, metrics, log, stopped)
}

fn serve(
    mut host: Receiver,
    metrics: Option<SocketAddr>,
    log: fn(Event),
    stopped: mpsc::Receiver<()>,
) -> Result<(), Event> {
    use openplayd::telemetry::{Metrics, http::Exporter};
    let exporter = if let Some(addr) = metrics {
        let counters = Metrics::default();
        host = host.with_metrics(counters.clone());
        Some(Exporter::bind(addr, counters).map_err(|_| Event::MetricsFailed)?)
    } else {
        None
    };
    let mut running = host.start().map_err(diagnostic)?;
    log(Event::Listening(running.local_addr()));
    if let Some(ref exporter) = exporter {
        eprintln!("openplayd: metrics on {}", exporter.local_addr());
    }
    while !running.is_finished()
        && matches!(
            stopped.recv_timeout(Duration::from_millis(10)),
            Err(mpsc::RecvTimeoutError::Timeout)
        )
    {
        for event in running.outcomes().try_iter().take(64) {
            if event == SessionOutcome::Failed {
                log(Event::ConnectionFailed);
            }
        }
    }
    running.shutdown().map_err(diagnostic)
}

fn diagnostic(error: Error) -> Event {
    match error {
        Error::InvalidConfig => Event::Usage,
        Error::PortInUse => Event::PortInUse,
        Error::Bind => Event::BindFailed,
        Error::Listener | Error::ShutdownTimeout => Event::ListenerFailed,
        Error::Worker => Event::WorkerFailed,
        Error::Sink | Error::Publication => Event::ConnectionFailed,
        #[cfg(feature = "discovery")]
        Error::Discovery => Event::DiscoveryFailed,
        #[cfg(feature = "discovery")]
        Error::LanBlocked => Event::LanBlocked,
        #[cfg(feature = "discovery")]
        Error::Interface => Event::InterfaceFailed,
        #[cfg(feature = "discovery")]
        Error::Withdrawal => Event::WithdrawalFailed,
        #[cfg(all(feature = "discovery", feature = "pairing"))]
        Error::Provider => Event::NativeUnavailable,
    }
}
