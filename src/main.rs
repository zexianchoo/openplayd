mod config;
mod diagnostics;
mod ingress;

use config::{Capabilities, Config, Endpoint, MAX_CONNECTIONS};
use diagnostics::Event;
use std::{
    env,
    io::{self, ErrorKind},
    net::{SocketAddr, TcpListener, TcpStream},
    process::ExitCode,
    sync::{Arc, mpsc},
    thread,
    time::Duration,
};

fn main() -> ExitCode {
    if env::args_os().nth(1).is_some_and(|arg| arg == "--receive") {
        return ingress::run();
    }
    let result = Config::parse(env::args_os().skip(1))
        .map_err(|_| Event::Usage)
        .and_then(|config| run(config, diagnostics::stderr));
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(event) => {
            diagnostics::stderr(event);
            ExitCode::FAILURE
        }
    }
}

fn run(config: Config, log: fn(Event)) -> Result<(), Event> {
    // Install before binding. The callback never blocks on the accept loop or
    // touches the registration. Repeated Ctrl+C requests coalesce.
    let (stop, stopped) = mpsc::sync_channel(1);
    ctrlc::set_handler(move || {
        let _ = stop.try_send(());
    })
    .map_err(|_| Event::SignalFailed)?;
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
            admit(config.capabilities, log, stopped, || {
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
            use std::time::Instant;

            let mut listener = AdvertisedListener::bind(true, Some(addr))
                .map_err(|err| match err.kind() {
                    ErrorKind::AddrInUse => Event::PortInUse,
                    _ => Event::DiscoveryFailed,
                })?
                .ok_or(Event::DiscoveryFailed)?;
            log(Event::Listening(
                listener.local_addr().map_err(|_| Event::ListenerFailed)?,
            ));
            let mut checked = Instant::now();
            let result = admit(config.capabilities, log, stopped, || {
                if checked.elapsed() >= Duration::from_secs(1) {
                    listener
                        .check_interface()
                        .map_err(|_| Event::InterfaceFailed)?;
                    checked = Instant::now();
                }
                poll_accept(listener.accept())
            });
            listener.shutdown().map_err(|_| Event::WithdrawalFailed)?;
            result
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

fn admit(
    capabilities: Capabilities,
    log: fn(Event),
    stopped: mpsc::Receiver<()>,
    mut accept: impl FnMut() -> Result<Option<TcpStream>, Event>,
) -> Result<(), Event> {
    let serve = match capabilities {
        Capabilities::OptionsOnly => openplayd::serve,
    };
    let slots = Arc::new(());
    while let Err(mpsc::TryRecvError::Empty) = stopped.try_recv() {
        let Some(stream) = accept()? else {
            if matches!(
                stopped.recv_timeout(Duration::from_millis(10)),
                Err(mpsc::RecvTimeoutError::Timeout)
            ) {
                continue;
            }
            break;
        };
        // Only this accept loop creates permits. Workers only drop them.
        if Arc::strong_count(&slots) > MAX_CONNECTIONS {
            continue;
        }
        let permit = Arc::clone(&slots);
        thread::Builder::new()
            .spawn(move || {
                let _permit = permit;
                if serve(stream).is_err() {
                    log(Event::ConnectionFailed);
                }
            })
            .map_err(|_| Event::WorkerFailed)?;
    }
    Ok(())
}
