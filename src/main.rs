mod config;
mod diagnostics;
mod ingress;

use config::{Capabilities, Config, MAX_CONNECTIONS};
use diagnostics::Event;
use std::{env, io::ErrorKind, net::TcpListener, process::ExitCode, sync::Arc, thread};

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
    let serve = match config.capabilities {
        Capabilities::OptionsOnly => openplayd::serve,
    };
    let listener = TcpListener::bind(config.address()).map_err(|err| match err.kind() {
        ErrorKind::AddrInUse => Event::PortInUse,
        _ => Event::BindFailed,
    })?;
    log(Event::Listening(
        listener.local_addr().map_err(|_| Event::ListenerFailed)?,
    ));
    let slots = Arc::new(());
    for incoming in listener.incoming() {
        let stream = incoming.map_err(|_| Event::ListenerFailed)?;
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
