//! Standalone fixture: stdin stop instead of process-wide signal handling.
use openplayd::{
    Profile,
    receiver::{Error, Ingress, Receiver},
};
use std::{
    env,
    io::{self, Read},
    net::Ipv4Addr,
    process::ExitCode,
};

fn number(value: &str, max_digits: usize) -> Result<u16, Error> {
    if value.len() > max_digits || !value.bytes().all(|c| c.is_ascii_digit()) {
        return Err(Error::InvalidConfig);
    }
    value.parse().map_err(|_| Error::InvalidConfig)
}

fn run(args: &[String]) -> Result<(), Error> {
    if let [flag, kind, port, rest @ ..] = args
        && flag == "--receive"
    {
        let profile = match kind.as_str() {
            "l16" => Profile::L16,
            "h264" => Profile::H264,
            _ => return Err(Error::InvalidConfig),
        };
        let count = match rest {
            [] => 1,
            [option, value] if profile == Profile::L16 && option == "--sessions" => {
                number(value, 4)?
            }
            _ => return Err(Error::InvalidConfig),
        };
        let addr = (Ipv4Addr::LOCALHOST, number(port, 5)?).into();
        let receiver = Ingress::new(addr, profile, count)?.start(|_| Ok(io::stdout()))?;
        eprintln!("openplayd: RTSP on {}", receiver.local_addr());
        return receiver.wait();
    }
    let [flag, port] = args else {
        return Err(Error::InvalidConfig);
    };
    if flag != "--port" {
        return Err(Error::InvalidConfig);
    }
    let mut receiver =
        Receiver::loopback((Ipv4Addr::LOCALHOST, number(port, 5)?).into())?.start()?;
    eprintln!("openplayd: RTSP on {}", receiver.local_addr());
    let _ = io::stdin().read(&mut [0]);
    receiver.shutdown()
}

fn main() -> ExitCode {
    let args: Vec<_> = env::args_os()
        .skip(1)
        .map(|a| a.into_string().unwrap_or_default())
        .collect();
    match run(&args) {
        Ok(()) => ExitCode::SUCCESS,
        Err(_) if args.first().is_some_and(|arg| arg == "--receive") => {
            eprintln!("openplayd: receive failed (usage: --receive l16|h264 PORT [--sessions N])");
            ExitCode::FAILURE
        }
        Err(error) => {
            eprintln!(
                "openplayd: {}",
                match error {
                    Error::PortInUse => "port in use",
                    Error::InvalidConfig => "usage: openplayd [--port PORT]",
                    _ => "receiver failed",
                }
            );
            ExitCode::FAILURE
        }
    }
}
