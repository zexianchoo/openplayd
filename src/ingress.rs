//! The output profile is selected by the local operator, never by the publisher.
use openplayd::{Profile, receiver::Ingress};
use std::{ffi::OsString, io, net::Ipv4Addr, process::ExitCode};

pub fn run(args: impl Iterator<Item = OsString>) -> ExitCode {
    match listen(args) {
        Ok(()) => ExitCode::SUCCESS,
        Err(_) => {
            eprintln!("openplayd: receive failed (usage: --receive l16|h264 PORT [--sessions N])");
            ExitCode::FAILURE
        }
    }
}

fn listen(mut args: impl Iterator<Item = OsString>) -> io::Result<()> {
    let profile = match args.next().as_deref().and_then(|arg| arg.to_str()) {
        Some("l16") => Profile::L16,
        Some("h264") => Profile::H264,
        _ => return Err(io::ErrorKind::InvalidInput.into()),
    };
    let port = args
        .next()
        .and_then(|arg| {
            arg.to_str()
                .filter(|s| s.len() <= 5 && s.bytes().all(|c| c.is_ascii_digit()))?
                .parse::<u16>()
                .ok()
        })
        .ok_or(io::ErrorKind::InvalidInput)?;
    let count = match args.next() {
        None => 1,
        Some(flag) if flag == "--sessions" && profile == Profile::L16 => args
            .next()
            .and_then(|arg| {
                arg.to_str()
                    .filter(|s| s.len() <= 4 && s.bytes().all(|c| c.is_ascii_digit()))?
                    .parse::<u16>()
                    .ok()
            })
            .filter(|n| (1..=1000).contains(n))
            .ok_or(io::ErrorKind::InvalidInput)?,
        _ => return Err(io::ErrorKind::InvalidInput.into()),
    };
    if args.next().is_some() {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    let running = Ingress::new((Ipv4Addr::LOCALHOST, port).into(), profile, count)
        .and_then(|input| input.start(|_| Ok(io::BufWriter::new(io::stdout()))))
        .map_err(io::Error::other)?;
    eprintln!("openplayd: RTSP on {}", running.local_addr());
    running.wait().map_err(io::Error::other)
}
