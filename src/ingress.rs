//! The output profile is selected by the local operator, never by the publisher.
use openplayd::{Profile, receive};
use std::{
    ffi::OsString,
    io::{self, Write},
    net::{Ipv4Addr, TcpListener},
    process::ExitCode,
};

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
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, port))?;
    eprintln!("openplayd: RTSP on {}", listener.local_addr()?);
    let mut out = io::BufWriter::new(io::stdout().lock());
    // Only PCM has a fixed output format across publishers. Release the
    // listener before serving the last (by default only) connection.
    for _ in 1..count {
        receive(listener.accept()?.0, profile, &mut out)?;
        out.flush()?;
    }
    let (socket, _) = listener.accept()?;
    drop(listener);
    receive(socket, profile, &mut out)?;
    out.flush()
}
