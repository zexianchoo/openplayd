//! The output profile is selected by the local operator, never by the publisher.
use openplayd::{Profile, receive};
use std::{
    env,
    io::{self, Write},
    net::{Ipv4Addr, TcpListener},
    process::ExitCode,
};

pub fn run() -> ExitCode {
    match listen() {
        Ok(()) => ExitCode::SUCCESS,
        Err(_) => {
            eprintln!("openplayd: receive failed (usage: --receive l16|h264 PORT)");
            ExitCode::FAILURE
        }
    }
}

fn listen() -> io::Result<()> {
    let mut args = env::args_os().skip(2);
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
    if args.next().is_some() {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, port))?;
    eprintln!("openplayd: RTSP on {}", listener.local_addr()?);
    let (socket, _) = listener.accept()?;
    drop(listener);
    let mut out = io::BufWriter::new(io::stdout().lock());
    receive(socket, profile, &mut out)?;
    out.flush()
}
