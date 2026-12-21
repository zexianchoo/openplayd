//! Loopback RTSP probe and isolated playback fixture controls. The probe
//! does not authenticate sessions or play media.
pub mod playback;
mod rtsp;
use std::{
    io::{self, BufRead, BufReader, Read, Write},
    net::TcpStream,
    time::{Duration, Instant},
};

const LIMIT: usize = 16 * 1024;
const TIMEOUT: Duration = Duration::from_secs(15);

pub fn serve(mut socket: TcpStream) -> io::Result<()> {
    socket.set_write_timeout(Some(TIMEOUT))?;
    let mut input = BufReader::new(socket.try_clone()?);
    let mut frame = Vec::new();
    loop {
        frame.clear();
        let start = Instant::now();
        while !frame.ends_with(b"\r\n\r\n") {
            if frame.len() == LIMIT {
                return Ok(());
            }
            let remaining = TIMEOUT.saturating_sub(start.elapsed());
            if remaining.is_zero() {
                return Ok(());
            }
            input.get_ref().set_read_timeout(Some(remaining))?;
            let mut bounded = (&mut input).take((LIMIT - frame.len()) as u64);
            if bounded.read_until(b'\n', &mut frame)? == 0 {
                return Ok(());
            }
        }
        let Some(request) = rtsp::parse(&frame) else {
            socket.write_all(b"RTSP/1.0 400 Bad Request\r\nContent-Length: 0\r\n\r\n")?;
            return Ok(());
        };
        request.respond(&mut socket)?;
    }
}
