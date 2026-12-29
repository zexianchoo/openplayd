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

// A shutdown on a duplicate socket need not wake an already pending Winsock
// recv. Check the worker's stop flag between bounded waits, without restarting
// the header deadline or losing buffered bytes on a short timeout.
#[cfg(any(windows, test))]
pub(crate) fn serve_windows_probe(
    socket: TcpStream,
    cancelled: &std::sync::atomic::AtomicBool,
) -> io::Result<()> {
    use std::sync::atomic::{AtomicBool, Ordering};

    struct ProbeReader<'a> {
        socket: &'a TcpStream,
        cancelled: &'a AtomicBool,
        deadline: Instant,
    }
    impl Read for ProbeReader<'_> {
        fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
            while !self.cancelled.load(Ordering::Acquire) {
                let left = self.deadline.saturating_duration_since(Instant::now());
                if left.is_zero() {
                    return Err(io::ErrorKind::TimedOut.into());
                }
                self.socket
                    .set_read_timeout(Some(left.min(Duration::from_millis(200))))?;
                match self.socket.read(buf) {
                    Err(e)
                        if matches!(
                            e.kind(),
                            io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut
                        ) =>
                    {
                        continue;
                    }
                    result => return result,
                }
            }
            Ok(0)
        }
    }

    impl ChunkReader for ProbeReader<'_> {
        fn begin_frame(&mut self) {
            self.deadline = Instant::now() + TIMEOUT;
        }
    }
    socket.set_write_timeout(Some(TIMEOUT))?;
    let input = ProbeReader {
        socket: &socket,
        cancelled,
        deadline: Instant::now(),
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
