//! Workers of one mirror session. Dropping either stops and joins its thread.
use super::{Output, sync::Picture};
use crate::{
    media::sealed::{Packet, SealedVideo},
    output::video::stats::{Delivery, session::Meter},
};
use std::{
    io::{self, Read},
    net::{Shutdown, SocketAddr, TcpListener, TcpStream, UdpSocket},
    sync::{
        Arc, Mutex, PoisonError,
        atomic::{AtomicBool, Ordering},
        mpsc::{self, RecvTimeoutError, Sender},
    },
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};

/// Time a sender has to open the video connection it asked for.
const CONNECT_LIMIT: Duration = Duration::from_secs(10);
/// How often a blocked read checks for a stop. Closing the socket did not wake
/// that read in Windows CI.
const STOP_POLL: Duration = Duration::from_millis(100);

struct Shared {
    meter: Meter,
    stop: AtomicBool,
    socket: Mutex<Option<TcpStream>>,
}

impl Shared {
    fn stopped(&self) -> bool {
        self.stop.load(Ordering::SeqCst)
    }
}

pub struct Video {
    port: u16,
    shared: Arc<Shared>,
    worker: Option<JoinHandle<()>>,
}

impl Video {
    /// Listens beside `control` for one connection from the same host. A failure
    /// closes `control`, which ends the whole session.
    pub fn start(
        control: &TcpStream,
        video: SealedVideo,
        output: Output,
        picture: Picture,
        meter: Meter,
    ) -> io::Result<Self> {
        let mut local = control.local_addr()?;
        local.set_port(0);
        let listener = TcpListener::bind(local)?;
        listener.set_nonblocking(true)?;
        let port = listener.local_addr()?.port();
        let peer = control.peer_addr()?;
        let control = control.try_clone()?;
        let shared = Arc::new(Shared {
            meter,
            stop: AtomicBool::default(),
            socket: Mutex::default(),
        });
        let state = shared.clone();
        let worker = thread::Builder::new().spawn(move || {
            if receive(listener, peer, video, output, &picture, &state).is_err() {
                let _ = control.shutdown(Shutdown::Both);
            }
        })?;
        Ok(Self {
            port,
            shared,
            worker: Some(worker),
        })
    }

    pub fn port(&self) -> u16 {
        self.port
    }
    pub fn feedback(&self, body: &[u8]) {
        self.shared.meter.feedback(body);
    }
}

impl Drop for Video {
    fn drop(&mut self) {
        self.shared.stop.store(true, Ordering::SeqCst);
        let socket = self.shared.socket.lock();
        if let Some(socket) = &*socket.unwrap_or_else(PoisonError::into_inner) {
            let _ = socket.shutdown(Shutdown::Both);
        }
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}

fn receive(
    listener: TcpListener,
    peer: SocketAddr,
    mut video: SealedVideo,
    mut output: Output,
    picture: &Picture,
    shared: &Shared,
) -> io::Result<()> {
    let Some(mut socket) = accept(&listener, peer, shared)? else {
        return Ok(());
    };
    drop(listener);
    socket.set_read_timeout(Some(STOP_POLL))?;
    let mut chunk = vec![0; 64 * 1024];
    let mut format = Vec::new();
    let mut wait_for_idr = false;
    while !shared.stopped() {
        let count = match socket.read(&mut chunk) {
            Ok(count) => count,
            Err(_) if shared.stopped() => return Ok(()),
            Err(e)
                if matches!(
                    e.kind(),
                    io::ErrorKind::Interrupted
                        | io::ErrorKind::TimedOut
                        | io::ErrorKind::WouldBlock
                ) =>
            {
                continue;
            }
            Err(e) => return Err(e),
        };
        if count == 0 {
            return Ok(());
        }
        video.push(&chunk[..count]);
        while let Some(packet) = video
            .next_packet()
            .map_err(|_| io::ErrorKind::InvalidData)?
        {
            if shared.stopped() {
                return Ok(());
            }
            match packet {
                Packet::Codec { sps, annex_b } => {
                    output.write_all(&annex_b)?;
                    #[cfg(unix)]
                    if let Some((g, tap)) = &picture.export {
                        let _ = tap.picture(*g, 0, false, &annex_b);
                    }
                    // Only a new sequence set needs a full picture to start from.
                    if format != sps {
                        format = sps;
                        wait_for_idr = true;
                    }
                }
                Packet::Frame {
                    timestamp,
                    idr,
                    sps,
                    sets,
                    annex_b,
                } => {
                    if let Some(sps) = sps {
                        format = sps;
                    }
                    wait_for_idr &= !idr;
                    if wait_for_idr {
                        shared.meter.record(Delivery::Dropped);
                        // The picture depends on the old format, but later ones may
                        // need its sets. The player still has to be open.
                        output.write_all(&sets)?;
                        output.flush()?;
                    } else {
                        let write = output.write_all(&annex_b);
                        shared.meter.record(if write.is_ok() {
                            Delivery::Submitted
                        } else {
                            Delivery::Dropped
                        });
                        write?;
                        picture.shown(timestamp, Instant::now());
                        #[cfg(unix)]
                        if let Some((g, tap)) = &picture.export {
                            let _ = tap.picture(*g, timestamp, true, &annex_b);
                        }
                    }
                }
                Packet::Performance(bytes) => shared.meter.feedback(&bytes),
                Packet::Other => {}
            }
        }
    }
    Ok(())
}

/// `None` once stopped. Connections from any other host are dropped.
fn accept(
    listener: &TcpListener,
    peer: SocketAddr,
    shared: &Shared,
) -> io::Result<Option<TcpStream>> {
    let start = Instant::now();
    while !shared.stopped() {
        match listener.accept() {
            Ok((socket, from)) if from.ip() == peer.ip() => {
                socket.set_nonblocking(false)?;
                let held = Some(socket.try_clone()?);
                *shared.socket.lock().unwrap_or_else(PoisonError::into_inner) = held;
                // Stop may have run before the socket was there to close.
                return Ok((!shared.stopped()).then_some(socket));
            }
            Ok(_) => {}
            Err(e)
                if matches!(
                    e.kind(),
                    io::ErrorKind::WouldBlock
                        | io::ErrorKind::Interrupted
                        | io::ErrorKind::ConnectionAborted
                ) => {}
            Err(e) => return Err(e),
        }
        if start.elapsed() >= CONNECT_LIMIT {
            return Err(io::ErrorKind::TimedOut.into());
        }
        thread::sleep(Duration::from_millis(20));
    }
    Ok(None)
}

/// Asks the sender for its clock every two seconds, which senders expect from a
/// receiver. The answers are not used: sound is lined up with the picture, and
/// both carry the sender's own clock.
pub struct Timing {
    port: u16,
    stop: Option<Sender<()>>,
    worker: Option<JoinHandle<()>>,
}

impl Timing {
    pub fn start(control: &TcpStream, sender_port: u16) -> io::Result<Self> {
        let mut local = control.local_addr()?;
        local.set_port(0);
        let mut sender = control.peer_addr()?;
        sender.set_port(sender_port);
        let socket = UdpSocket::bind(local)?;
        socket.set_nonblocking(true)?;
        let port = socket.local_addr()?.port();
        let (stop, stopped) = mpsc::channel();
        let worker = thread::Builder::new().spawn(move || {
            let start = Instant::now();
            loop {
                // Lost requests and answers are normal here, so errors are too.
                // A busy peer must not keep the timing worker alive on teardown.
                for _ in 0..32 {
                    if socket.recv_from(&mut [0; 128]).is_err() {
                        break;
                    }
                }
                let _ = socket.send_to(&request(start.elapsed()), sender);
                let wait = stopped.recv_timeout(Duration::from_secs(2));
                if wait != Err(RecvTimeoutError::Timeout) {
                    return;
                }
            }
        })?;
        Ok(Self {
            port,
            stop: Some(stop),
            worker: Some(worker),
        })
    }

    pub fn port(&self) -> u16 {
        self.port
    }
}

impl Drop for Timing {
    fn drop(&mut self) {
        self.stop = None;
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}

/// An NTP-style request whose transmit time is seconds and a 32-bit fraction.
fn request(at: Duration) -> [u8; 32] {
    let mut packet = [0; 32];
    packet[..4].copy_from_slice(&[0x80, 0xd2, 0x00, 0x07]);
    let fraction = (u64::from(at.subsec_nanos()) << 32) / 1_000_000_000;
    packet[24..].copy_from_slice(&(((at.as_secs() + 1) << 32) | fraction).to_be_bytes());
    packet
}
