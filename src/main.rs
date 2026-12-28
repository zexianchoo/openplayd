mod config;
mod diagnostics;
mod ingress;

use config::{
    Capabilities, Config, Endpoint, MAX_CONNECTIONS, Sound, media_options, mirror_options,
    native_address,
};
use diagnostics::Event;
use std::{
    env,
    io::{self, ErrorKind},
    net::{Shutdown, SocketAddr, TcpListener, TcpStream},
    process::ExitCode,
    sync::mpsc,
    thread,
    time::Duration,
};

fn main() -> ExitCode {
    let mut args = env::args_os().skip(1).peekable();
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
    if mode == Some("--receive") {
        return ingress::run(args.skip(1));
    }
    let result = if matches!(mode, Some("--native" | "--mirror" | "--direct")) {
        let options = match mode {
            Some("--mirror") => mirror_options(args.skip(1))
                .map(|(addr, direct, sound)| {
                    let mirror = true;
                    (
                        addr,
                        Some(Media {
                            mirror,
                            direct,
                            sound,
                        }),
                    )
                })
                .map_err(|()| Event::MirrorUsage),
            Some("--direct") => media_options(args.skip(1))
                .map(|(addr, sound)| {
                    let (mirror, direct) = (false, true);
                    (
                        addr,
                        Some(Media {
                            mirror,
                            direct,
                            sound,
                        }),
                    )
                })
                .map_err(|()| Event::DirectUsage),
            _ => native_address(args.skip(1))
                .map(|addr| (addr, None))
                .map_err(|()| Event::NativeUsage),
        };
        options.and_then(|(addr, media)| run_native(addr, media, diagnostics::stderr))
    } else {
        Config::parse(args)
            .map_err(|_| Event::Usage)
            .and_then(|config| run(config, diagnostics::stderr))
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

/// What `--mirror` or `--direct` was asked for.
#[cfg_attr(
    not(all(feature = "discovery", feature = "mirroring")),
    expect(dead_code, reason = "refused in this build")
)]
struct Media {
    mirror: bool,
    direct: bool,
    sound: Sound,
}

#[cfg(not(all(feature = "discovery", feature = "mirroring")))]
impl Media {
    fn unavailable(&self) -> Event {
        match self.direct {
            true => Event::DirectUnavailable,
            false => Event::MirrorUnavailable,
        }
    }
}

#[cfg(not(all(feature = "discovery", feature = "pairing")))]
fn run_native(_: SocketAddr, media: Option<Media>, _: fn(Event)) -> Result<(), Event> {
    Err(media.map_or(Event::NativeUnavailable, |media| media.unavailable()))
}

#[cfg(all(feature = "discovery", feature = "pairing"))]
fn run_native(addr: SocketAddr, media: Option<Media>, log: fn(Event)) -> Result<(), Event> {
    use openplayd::{discovery::AdvertisedListener, native::Receiver};
    use std::io::{IsTerminal, Write};

    // The PIN is for a person at this terminal. Never let it reach a log file.
    if !io::stdout().is_terminal() {
        return Err(Event::NeedsTerminal);
    }
    let stopped = stop_signal()?;
    let receiver = Receiver::new(|pin| {
        let _ = writeln!(io::stdout(), "Pairing PIN: {pin}");
    });
    let receiver = std::sync::Arc::new(match media {
        Some(media) => with_players(receiver, media, log)?,
        None => receiver,
    });
    let identity = receiver.identity().map_err(|_| Event::NativeUnavailable)?;
    let listener =
        AdvertisedListener::bind_native(addr, Some(identity)).map_err(advertise_error)?;
    run_advertised(listener, log, stopped, move |stream| receiver.serve(stream))
}

#[cfg(all(feature = "discovery", feature = "mirroring"))]
fn with_players(
    receiver: openplayd::native::Receiver,
    media: Media,
    #[cfg_attr(not(feature = "direct"), expect(unused_variables))] log: fn(Event),
) -> Result<openplayd::native::Receiver, Event> {
    use openplayd::{
        mirror::{OpenOutput, Output, Outputs},
        output::player::Player,
    };

    #[cfg(not(feature = "direct"))]
    if media.direct {
        return Err(Event::DirectUnavailable);
    }
    let player = Player::find("ffplay").map_err(|_| Event::PlayerMissing)?;
    let sound = |player: &Player| match &media.sound {
        Sound::Off => None,
        Sound::Default => Some(player.for_sound(None)),
        Sound::Device(name) => Some(player.for_sound(Some(name.clone()))),
    };
    if let Some(sound) = sound(&player) {
        sound.check_sound().map_err(|e| match e.kind() {
            ErrorKind::Unsupported => Event::SoundNotSelectable,
            ErrorKind::NotFound => Event::SoundUnavailable,
            _ => Event::SoundCheckFailed,
        })?;
    }
    let opens =
        |player: Player| -> OpenOutput { Box::new(move || Ok(Box::new(player.open()?) as Output)) };
    #[cfg(feature = "direct")]
    let receiver = if media.direct {
        use openplayd::direct::{self, Picture, Policy};

        // Running it is the same check for any program of FFmpeg.
        Player::find("ffmpeg").map_err(|_| Event::DecoderMissing)?;
        let picture = Picture {
            width: 1280,
            height: 720,
            rate: 30,
        };
        receiver.with_direct(direct::Outputs {
            decoder: "ffmpeg".into(),
            picture,
            video: opens(player.for_pictures(picture)),
            sound: sound(&player).map(opens),
            policy: Policy::public(),
            notice: Box::new(move |notice| log(Event::Playback(notice))),
        })
    } else {
        receiver
    };
    if !media.mirror {
        return Ok(receiver);
    }
    Ok(receiver.with_mirroring(Outputs {
        sound: sound(&player).map(opens),
        video: opens(player),
    }))
}

#[cfg(all(feature = "discovery", feature = "pairing", not(feature = "mirroring")))]
fn with_players(
    _: openplayd::native::Receiver,
    media: Media,
    _: fn(Event),
) -> Result<openplayd::native::Receiver, Event> {
    Err(media.unavailable())
}

#[cfg(feature = "discovery")]
fn advertise_error(err: io::Error) -> Event {
    match err.kind() {
        ErrorKind::AddrInUse => Event::PortInUse,
        // What macOS returns when Local Network access is denied.
        ErrorKind::HostUnreachable => Event::LanBlocked,
        _ => Event::DiscoveryFailed,
    }
}

#[cfg(feature = "discovery")]
fn run_advertised(
    mut listener: openplayd::discovery::AdvertisedListener,
    log: fn(Event),
    stopped: mpsc::Receiver<()>,
    serve: impl Fn(TcpStream) -> io::Result<()> + Clone + Send + 'static,
) -> Result<(), Event> {
    log(Event::Listening(
        listener.local_addr().map_err(|_| Event::ListenerFailed)?,
    ));
    let mut checked = std::time::Instant::now();
    let result = admit(serve, log, stopped, || {
        if checked.elapsed() >= Duration::from_secs(1) {
            listener
                .check_interface()
                .map_err(|_| Event::InterfaceFailed)?;
            checked = std::time::Instant::now();
        }
        poll_accept(listener.accept())
    });
    listener.shutdown().map_err(|_| Event::WithdrawalFailed)?;
    result
}

fn run(config: Config, log: fn(Event)) -> Result<(), Event> {
    let stopped = stop_signal()?;
    let serve = match config.capabilities {
        Capabilities::OptionsOnly => openplayd::serve,
    };
    match config.endpoint {
        Endpoint::Loopback(addr) => {
            let listener = TcpListener::bind(addr).map_err(|err| match err.kind() {
                ErrorKind::AddrInUse => Event::PortInUse,
                _ => Event::BindFailed,
            })?;
            listener
                .set_nonblocking(true)
                .map_err(|_| Event::ListenerFailed)?;
            log(Event::Listening(
                listener.local_addr().map_err(|_| Event::ListenerFailed)?,
            ));
            admit(serve, log, stopped, || {
                let accepted = poll_accept(listener.accept())?;
                if let Some(stream) = &accepted {
                    stream
                        .set_nonblocking(false)
                        .map_err(|_| Event::ListenerFailed)?;
                }
                Ok(accepted)
            })
        }
        #[cfg(feature = "discovery")]
        Endpoint::Advertised(addr) => {
            use openplayd::discovery::AdvertisedListener;

            let listener = AdvertisedListener::bind(true, Some(addr))
                .map_err(advertise_error)?
                .ok_or(Event::DiscoveryFailed)?;
            run_advertised(listener, log, stopped, serve)
        }
    }
}

fn poll_accept(result: io::Result<(TcpStream, SocketAddr)>) -> Result<Option<TcpStream>, Event> {
    match result {
        Ok((stream, _)) => Ok(Some(stream)),
        Err(e) if matches!(e.kind(), ErrorKind::WouldBlock | ErrorKind::Interrupted) => Ok(None),
        Err(_) => Err(Event::ListenerFailed),
    }
}

struct Workers(Vec<(TcpStream, thread::JoinHandle<()>)>);

impl Workers {
    fn reap(&mut self) -> Result<(), Event> {
        for i in (0..self.0.len()).rev() {
            if self.0[i].1.is_finished() {
                let (_, worker) = self.0.swap_remove(i);
                worker.join().map_err(|_| Event::WorkerFailed)?;
            }
        }
        Ok(())
    }
}

impl Drop for Workers {
    fn drop(&mut self) {
        // Wake every blocked read/write before waiting for any worker.
        for (socket, _) in &self.0 {
            let _ = socket.shutdown(Shutdown::Both);
        }
        for (_, worker) in self.0.drain(..) {
            let _ = worker.join();
        }
    }
}

fn admit(
    serve: impl Fn(TcpStream) -> io::Result<()> + Clone + Send + 'static,
    log: fn(Event),
    stopped: mpsc::Receiver<()>,
    mut accept: impl FnMut() -> Result<Option<TcpStream>, Event>,
) -> Result<(), Event> {
    let mut workers = Workers(Vec::with_capacity(MAX_CONNECTIONS));
    while let Err(mpsc::TryRecvError::Empty) = stopped.try_recv() {
        workers.reap()?;
        let Some(stream) = accept()? else {
            if matches!(
                stopped.recv_timeout(Duration::from_millis(10)),
                Err(mpsc::RecvTimeoutError::Timeout)
            ) {
                continue;
            }
            break;
        };
        if workers.0.len() >= MAX_CONNECTIONS {
            continue;
        }
        let cancel = stream.try_clone().map_err(|_| Event::WorkerFailed)?;
        let serve = serve.clone();
        let worker = thread::Builder::new()
            .spawn(move || {
                if serve(stream).is_err() {
                    log(Event::ConnectionFailed);
                }
            })
            .map_err(|_| Event::WorkerFailed)?;
        workers.0.push((cancel, worker));
    }
    Ok(())
}

#[cfg(all(test, feature = "discovery", target_os = "macos"))]
#[test]
fn denied_local_network_access_is_explained() {
    const EHOSTUNREACH: i32 = 65;
    let err = io::Error::from_raw_os_error(EHOSTUNREACH);
    assert!(matches!(advertise_error(err), Event::LanBlocked));
}

#[test]
fn stop_cancels_active_reads_before_returning() {
    use std::io::Read;
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let mut client = TcpStream::connect(listener.local_addr().unwrap()).unwrap();
    let (tx, rx) = mpsc::sync_channel(1);
    let mut accepted = Some(listener.accept().unwrap().0);
    assert!(
        admit(
            openplayd::serve,
            |_| {},
            rx,
            || {
                tx.send(()).unwrap();
                Ok(accepted.take())
            }
        )
        .is_ok()
    );
    client
        .set_read_timeout(Some(Duration::from_millis(500)))
        .unwrap();
    assert_eq!(client.read(&mut [0]).unwrap(), 0);
}
