mod h264;
mod ingress;
#[cfg_attr(
    not(all(feature = "discovery", feature = "pairing")),
    allow(dead_code, reason = "only native admission uses it")
)]
pub(crate) mod native;
use crate::control::{Frame, Response, dispatch};
pub use ingress::{Profile, receive};
use std::{
    io::{self, BufReader, Read, Write},
    net::TcpStream,
    time::{Duration, Instant},
};

#[cfg(test)]
mod replay;

const TIMEOUT: Duration = Duration::from_secs(15);

trait ChunkReader: Read {
    fn begin_frame(&mut self) {}
}

struct SocketReader<'a> {
    socket: &'a TcpStream,
    start: Instant,
}

impl ChunkReader for SocketReader<'_> {
    fn begin_frame(&mut self) {
        self.start = Instant::now();
    }
}

impl Read for SocketReader<'_> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        // One header deadline, even when a single line needs many reads.
        let remaining = TIMEOUT.saturating_sub(self.start.elapsed());
        if remaining.is_zero() {
            return Err(io::ErrorKind::TimedOut.into());
        }
        self.socket.set_read_timeout(Some(remaining))?;
        self.socket.read(buf)
    }
}

/// Serve one TCP connection until EOF, a terminal framing error or an I/O error.
pub fn serve(socket: TcpStream) -> io::Result<()> {
    socket.set_write_timeout(Some(TIMEOUT))?;
    let input = SocketReader {
        socket: &socket,
        start: Instant::now(),
    };
    run(input, &socket)
}

fn run(input: impl ChunkReader, mut output: impl Write) -> io::Result<()> {
    let mut input = BufReader::with_capacity(4096, input);
    let mut frame = Frame::default();
    loop {
        input.get_mut().begin_frame();
        let Some(bytes) = frame.read(&mut input)? else {
            return Ok(());
        };
        let response = dispatch(bytes);
        response.write_to(&mut output)?;
        if matches!(response, Response::BadRequest) {
            return Ok(());
        }
    }
}
