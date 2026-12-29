//! Instance-owned listeners. Construction validates policy without binding.
//! No signal handler, terminal, global logger or environment setup is needed.
//!
//! ```
//! use openplayd::receiver::{Capabilities, Receiver};
//! let receiver = Receiver::loopback(([127, 0, 0, 1], 0).into())?;
//! let mut running = receiver.start()?;
//! assert_ne!(running.local_addr().port(), 0);
//! assert_eq!(running.capabilities(), Capabilities::OptionsOnly);
//! running.shutdown()?;
//! # Ok::<(), openplayd::receiver::Error>(())
//! ```
use std::{
    io::{self, ErrorKind, Write},
    net::{Shutdown, SocketAddr, TcpListener, TcpStream},
    sync::{Arc, Weak, mpsc},
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};

#[cfg(feature = "discovery")]
use crate::discovery::AdvertisedListener;
use crate::telemetry::Metrics;
#[cfg(unix)]
use nix::poll::{PollFd, PollFlags, poll};
#[cfg(unix)]
use std::os::unix::net::UnixStream;
use std::sync::atomic::{AtomicBool, Ordering};

pub const MAX_CONNECTIONS: usize = 32;
const POLL: Duration = Duration::from_millis(10);
const STOP_LIMIT: Duration = Duration::from_secs(2);

/// Effective routes, not the capabilities compiled into this build.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Capabilities {
    OptionsOnly,
    L16,
    H264,
    /// The same feature word served by this provider in /info.
    #[cfg(all(feature = "discovery", feature = "pairing"))]
    Native {
        features: u64,
    },
}

/// A connection's terminal transport disposition, not a playback verdict.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum SessionOutcome {
    Closed,
    Failed,
    Refused,
    Cancelled,
}

/// No sender, address, OS message or provider error crosses this boundary.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Error {
    InvalidConfig,
    PortInUse,
    Bind,
    Listener,
    Worker,
    Sink,
    Publication,
    ShutdownTimeout,
    #[cfg(feature = "discovery")]
    Discovery,
    #[cfg(feature = "discovery")]
    LanBlocked,
    #[cfg(feature = "discovery")]
    Interface,
    #[cfg(feature = "discovery")]
    Withdrawal,
    #[cfg(all(feature = "discovery", feature = "pairing"))]
    Provider,
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "receiver: {self:?}")
    }
}
impl std::error::Error for Error {}

enum Endpoint {
    Local(SocketAddr),
    #[cfg(feature = "discovery")]
    Advertised(SocketAddr),
}

/// A validated, not yet started instance. Each start consumes its own providers.
pub struct Receiver {
    endpoint: Endpoint,
    metrics: Option<Metrics>,
    #[cfg(all(feature = "discovery", feature = "pairing"))]
    native: Option<crate::native::Receiver>,
}

impl Receiver {
    fn new(endpoint: Endpoint) -> Self {
        Self {
            endpoint,
            metrics: None,
            #[cfg(all(feature = "discovery", feature = "pairing"))]
            native: None,
        }
    }

    /// Local OPTIONS probe. Port zero requests an ephemeral port.
    pub fn loopback(addr: SocketAddr) -> Result<Self, Error> {
        if !addr.ip().is_loopback() {
            return Err(Error::InvalidConfig);
        }
        Ok(Self::new(Endpoint::Local(addr)))
    }

    /// Explicit opt-in to real multicast on start. No loopback fallback.
    #[cfg(feature = "discovery")]
    pub fn advertised(addr: SocketAddr) -> Result<Self, Error> {
        crate::discovery::requested(true, Some(addr)).map_err(|_| Error::InvalidConfig)?;
        Ok(Self::new(Endpoint::Advertised(addr)))
    }

    /// Retain a clone to read aggregate counters during and after the run.
    /// This does not open a listener or install a global recorder.
    pub fn with_metrics(mut self, metrics: Metrics) -> Self {
        self.metrics = Some(metrics);
        self
    }

    /// Replace the probe with a configured native provider. A loopback endpoint
    /// stays private. The caller owns the choice of private challenge and sinks.
    #[cfg(all(feature = "discovery", feature = "pairing"))]
    pub fn with_native(mut self, receiver: crate::native::Receiver) -> Self {
        self.native = Some(receiver);
        self
    }

    /// Bind synchronously. No handle escapes on partial initialization failure.
    pub fn start(self) -> Result<Running, Error> {
        #[cfg(all(feature = "discovery", feature = "pairing"))]
        if let Some(native) = self.native {
            let identity = native.identity().map_err(|_| Error::Provider)?;
            let caps = Capabilities::Native {
                features: identity.features,
            };
            let listener = match self.endpoint {
                Endpoint::Local(addr) => Listener::local(addr)?,
                Endpoint::Advertised(addr) => Listener::Advertised(
                    AdvertisedListener::bind_native(addr, Some(identity))
                        .map_err(advertise_error)?,
                ),
            };
            let native = native.with_metrics(self.metrics.clone());
            return listener.start(caps, self.metrics, move |socket, _| native.serve(socket));
        }
        let listener = match self.endpoint {
            Endpoint::Local(addr) => Listener::local(addr)?,
            #[cfg(feature = "discovery")]
            Endpoint::Advertised(addr) => Listener::Advertised(
                AdvertisedListener::bind(true, Some(addr))
                    .map_err(advertise_error)?
                    .ok_or(Error::Discovery)?,
            ),
        };
        #[cfg(not(windows))]
        let serve_probe = |socket, _: &AtomicBool| crate::serve(socket);
        #[cfg(windows)]
        let serve_probe = serve_windows_probe;
        listener.start(Capabilities::OptionsOnly, self.metrics, serve_probe)
    }
}

/// An explicit clear RTP route. One publisher at a time, with a finite number
/// of sessions. It cannot be combined with advertisement or native admission.
pub struct Ingress {
    addr: SocketAddr,
    profile: crate::Profile,
    sessions: u16,
}

/// Wake a cooperative sink even when its output queue is full.
pub struct Cancellation(mpsc::Receiver<()>);

impl Cancellation {
    /// True when stopping, false when the wait elapsed. Remains true after stop.
    pub fn wait_timeout(&self, timeout: Duration) -> bool {
        !matches!(
            self.0.recv_timeout(timeout),
            Err(mpsc::RecvTimeoutError::Timeout)
        )
    }
}

impl Ingress {
    pub fn new(addr: SocketAddr, profile: crate::Profile, sessions: u16) -> Result<Self, Error> {
        if !addr.ip().is_loopback()
            || !(1..=1000).contains(&sessions)
            || (profile == crate::Profile::H264 && sessions != 1)
        {
            return Err(Error::InvalidConfig);
        }
        Ok(Self {
            addr,
            profile,
            sessions,
        })
    }

    /// Open the caller-selected sink after binding and before admission. Use
    /// bounded writes or check the cancellation signal during backpressure.
    /// The library cannot forcibly interrupt arbitrary caller code.
    pub fn start<W: Write + Send + 'static>(
        self,
        open: impl FnOnce(Cancellation) -> io::Result<W>,
    ) -> Result<Running, Error> {
        let listener = Listener::local(self.addr)?;
        let addr = listener.local_addr()?;
        let (cancel, cancelled) = mpsc::sync_channel(0);
        let mut cancel = Some(cancel);
        let mut output = open(Cancellation(cancelled)).map_err(|_| Error::Sink)?;
        let caps = match self.profile {
            crate::Profile::L16 => Capabilities::L16,
            crate::Profile::H264 => Capabilities::H264,
        };
        Running::spawn(addr, caps, move |control| {
            let mut remaining = self.sessions;
            while !control.stopping() {
                let Some(stream) = listener.accept()? else {
                    listener.wait_for_input(&control)?;
                    continue;
                };
                remaining -= 1;
                if remaining == 0 {
                    // Preserve --receive's early release for the last publisher.
                    drop(listener);
                    return control.publish(stream, self.profile, &mut output, &mut cancel);
                }
                control.publish(stream, self.profile, &mut output, &mut cancel)?;
            }
            Ok(())
        })
    }
}

/// A single supervisor owns the listener and joins every connection worker.
#[must_use = "dropping the handle requests shutdown"]
pub struct Running {
    addr: SocketAddr,
    capabilities: Capabilities,
    outcomes: mpsc::Receiver<SessionOutcome>,
    stop: Option<mpsc::Sender<()>>,
    #[cfg(unix)]
    wake: Option<UnixStream>,
    supervisor: Option<JoinHandle<Result<(), Error>>>,
    result: Result<(), Error>,
}

impl Running {
    fn spawn(
        addr: SocketAddr,
        capabilities: Capabilities,
        run: impl FnOnce(Control) -> Result<(), Error> + Send + 'static,
    ) -> Result<Self, Error> {
        let (stop, stopped) = mpsc::channel();
        #[cfg(unix)]
        let (wake, wake_reader) = UnixStream::pair().map_err(|_| Error::Worker)?;
        let (events, outcomes) = mpsc::sync_channel(MAX_CONNECTIONS * 2);
        let control = Control {
            stopped,
            events,
            #[cfg(unix)]
            wake_reader,
        };
        let supervisor = thread::Builder::new()
            .spawn(move || run(control))
            .map_err(|_| Error::Worker)?;
        Ok(Self {
            addr,
            capabilities,
            outcomes,
            stop: Some(stop),
            #[cfg(unix)]
            wake: Some(wake),
            supervisor: Some(supervisor),
            result: Ok(()),
        })
    }

    pub fn local_addr(&self) -> SocketAddr {
        self.addr
    }

    pub fn capabilities(&self) -> Capabilities {
        self.capabilities
    }

    /// Bounded, best effort. A slow observer loses new events, never stalls a
    /// connection, admission or shutdown. No credentials or sender data.
    pub fn outcomes(&self) -> &mpsc::Receiver<SessionOutcome> {
        &self.outcomes
    }

    pub fn is_finished(&self) -> bool {
        self.supervisor.as_ref().is_none_or(JoinHandle::is_finished)
    }

    /// Wait for natural completion (e.g. the last publisher). Unlike shutdown
    /// this intentionally waits for input and does not request cancellation.
    pub fn wait(mut self) -> Result<(), Error> {
        self.join()
    }

    /// Stop admission and cancel blocked sockets. Success means all workers
    /// joined and all listeners were released. On timeout the supervisor still
    /// owns cleanup. Call again to await it, do not assume a restart is safe.
    pub fn shutdown(&mut self) -> Result<(), Error> {
        self.shutdown_timeout(STOP_LIMIT)
    }

    /// As [`Self::shutdown`], with a shorter wait. A zero budget requests
    /// cancellation and polls once. Longer budgets are capped at two seconds.
    pub fn shutdown_timeout(&mut self, budget: Duration) -> Result<(), Error> {
        let deadline = Instant::now() + budget.min(STOP_LIMIT);
        // Publish cancellation before waking either the idle listener or
        // a supervisor parked on a publication. Neither wake implies success.
        self.stop.take();
        #[cfg(unix)]
        self.wake.take();
        if let Some(supervisor) = &self.supervisor {
            supervisor.thread().unpark();
        }
        while !self.is_finished() {
            if Instant::now() >= deadline {
                return Err(Error::ShutdownTimeout);
            }
            thread::sleep(Duration::from_millis(1));
        }
        self.join()
    }

    fn join(&mut self) -> Result<(), Error> {
        if let Some(handle) = self.supervisor.take() {
            self.result = handle.join().unwrap_or(Err(Error::Worker));
        }
        self.result
    }
}

impl Drop for Running {
    fn drop(&mut self) {
        // Do not wait a second budget after an explicit timeout.
        if self.stop.is_some() {
            let _ = self.shutdown();
        }
    }
}

struct Control {
    stopped: mpsc::Receiver<()>,
    events: mpsc::SyncSender<SessionOutcome>,
    #[cfg(unix)]
    wake_reader: UnixStream,
}

impl Control {
    fn publish(
        &self,
        stream: TcpStream,
        profile: crate::Profile,
        output: &mut (impl Write + Send),
        cancel: &mut Option<mpsc::SyncSender<()>>,
    ) -> Result<(), Error> {
        let socket = stream.try_clone().map_err(|_| Error::Worker)?;
        use std::sync::atomic::{AtomicBool, Ordering};
        let completed = AtomicBool::new(false);
        thread::scope(|scope| {
            let supervisor = thread::current();
            let done = &completed;
            let worker = thread::Builder::new()
                .spawn_scoped(scope, move || {
                    let result =
                        crate::receive(stream, profile, output).and_then(|()| output.flush());
                    // Signal after flush, before thread exit. An unpark alone can
                    // arrive before is_finished() becomes true.
                    done.store(true, Ordering::Release);
                    supervisor.unpark();
                    result
                })
                .map_err(|_| Error::Worker)?;
            while !completed.load(Ordering::Acquire) && !worker.is_finished() && !self.stopping() {
                // Retain a bounded fallback for worker panic or a spurious wake.
                thread::park_timeout(POLL);
            }
            let stopping = !completed.load(Ordering::Acquire) && !worker.is_finished();
            if stopping {
                let _ = socket.shutdown(Shutdown::Both);
                cancel.take();
            }
            let result = worker.join().map_err(|_| Error::Worker)?;
            if stopping {
                self.report(SessionOutcome::Cancelled);
                Ok(())
            } else if result.is_err() {
                self.report(SessionOutcome::Failed);
                Err(Error::Publication)
            } else {
                self.report(SessionOutcome::Closed);
                Ok(())
            }
        })
    }

    fn stopping(&self) -> bool {
        !matches!(self.stopped.try_recv(), Err(mpsc::TryRecvError::Empty))
    }

    #[cfg(not(unix))]
    fn idle(&self) {
        let _ = self.stopped.recv_timeout(POLL);
    }

    fn report(&self, outcome: SessionOutcome) {
        let _ = self.events.try_send(outcome);
    }
}

#[cfg(feature = "discovery")]
fn advertise_error(err: io::Error) -> Error {
    match err.kind() {
        ErrorKind::AddrInUse => Error::PortInUse,
        ErrorKind::HostUnreachable => Error::LanBlocked,
        _ => Error::Discovery,
    }
}

enum Listener {
    Local(TcpListener),
    #[cfg(feature = "discovery")]
    Advertised(AdvertisedListener),
}

impl Listener {
    fn local(addr: SocketAddr) -> Result<Self, Error> {
        let listener = TcpListener::bind(addr).map_err(|err| match err.kind() {
            ErrorKind::AddrInUse => Error::PortInUse,
            _ => Error::Bind,
        })?;
        listener
            .set_nonblocking(true)
            .map_err(|_| Error::Listener)?;
        Ok(Self::Local(listener))
    }

    fn local_addr(&self) -> Result<SocketAddr, Error> {
        match self {
            Self::Local(listener) => listener.local_addr(),
            #[cfg(feature = "discovery")]
            Self::Advertised(listener) => listener.local_addr(),
        }
        .map_err(|_| Error::Listener)
    }

    #[cfg(unix)]
    fn input_fds<'a>(&'a self, control: &'a Control) -> Result<[PollFd<'a>; 2], Error> {
        use std::os::fd::AsFd;
        let socket = match self {
            Self::Local(socket) => socket,
            #[cfg(feature = "discovery")]
            Self::Advertised(service) => service.listener().map_err(|_| Error::Listener)?,
        };
        Ok([
            PollFd::new(socket.as_fd(), PollFlags::POLLIN),
            PollFd::new(control.wake_reader.as_fd(), PollFlags::POLLIN),
        ])
    }

    // Keep the idle cadence for reaping workers and checking interfaces.
    #[cfg(unix)]
    fn wait_for_input(&self, control: &Control) -> Result<(), Error> {
        let mut fds = self.input_fds(control)?;
        match poll(&mut fds, POLL.as_millis() as u16) {
            Ok(_) | Err(nix::errno::Errno::EINTR) => Ok(()),
            Err(_) => Err(Error::Listener),
        }
    }

    #[cfg(not(unix))]
    fn wait_for_input(&self, control: &Control) -> Result<(), Error> {
        control.idle();
        Ok(())
    }

    fn accept(&self) -> Result<Option<TcpStream>, Error> {
        let result = match self {
            Self::Local(listener) => listener.accept(),
            #[cfg(feature = "discovery")]
            Self::Advertised(listener) => listener.accept(),
        };
        match result {
            Ok((stream, _)) => {
                stream.set_nonblocking(false).map_err(|_| Error::Listener)?;
                Ok(Some(stream))
            }
            Err(e) if matches!(e.kind(), ErrorKind::WouldBlock | ErrorKind::Interrupted) => {
                Ok(None)
            }
            Err(_) => Err(Error::Listener),
        }
    }

    fn start(
        self,
        caps: Capabilities,
        metrics: Option<Metrics>,
        serve: impl Fn(TcpStream, &AtomicBool) -> io::Result<()> + Send + Sync + 'static,
    ) -> Result<Running, Error> {
        let addr = self.local_addr()?;
        Running::spawn(addr, caps, move |control| {
            self.run(control, metrics.as_ref(), Arc::new(serve))
        })
    }

    fn run(
        mut self,
        control: Control,
        metrics: Option<&Metrics>,
        serve: Arc<impl Fn(TcpStream, &AtomicBool) -> io::Result<()> + Send + Sync + 'static>,
    ) -> Result<(), Error> {
        let mut workers = Workers(Vec::with_capacity(MAX_CONNECTIONS));
        let result = self
            .admit(&control, metrics, serve, &mut workers)
            .and_then(|()| workers.reap(&control));
        workers.cancel();
        #[cfg(feature = "discovery")]
        let result = match &mut self {
            Self::Advertised(listener) => listener
                .shutdown()
                .map_err(|_| Error::Withdrawal)
                .and(result),
            Self::Local(_) => result,
        };
        drop(self);
        workers.join(&control).and(result)
    }

    fn admit(
        &mut self,
        control: &Control,
        metrics: Option<&Metrics>,
        serve: Arc<impl Fn(TcpStream, &AtomicBool) -> io::Result<()> + Send + Sync + 'static>,
        workers: &mut Workers,
    ) -> Result<(), Error> {
        #[cfg(feature = "discovery")]
        let mut checked = Instant::now();
        while !control.stopping() {
            workers.reap(control)?;
            #[cfg(feature = "discovery")]
            if let Self::Advertised(listener) = self
                && checked.elapsed() >= Duration::from_secs(1)
            {
                listener.check_interface().map_err(|_| Error::Interface)?;
                checked = Instant::now();
            }
            let Some(stream) = self.accept()? else {
                self.wait_for_input(control)?;
                continue;
            };
            if workers.0.len() >= MAX_CONNECTIONS {
                if let Some(metrics) = metrics {
                    metrics.rejected();
                }
                control.report(SessionOutcome::Refused);
                continue;
            }
            // Let the last socket close with the worker, not at the next reap.
            // A supervisor can still wake any live worker during shutdown.
            let guard = Arc::new(WorkerSocket {
                socket: stream.try_clone().map_err(|_| Error::Worker)?,
                cancelled: AtomicBool::new(false),
            });
            let cancel = Arc::downgrade(&guard);
            let serve = Arc::clone(&serve);
            let connection = metrics.map(Metrics::connected);
            let worker = thread::Builder::new()
                .spawn(move || {
                    let _connection = connection;
                    serve(stream, &guard.cancelled).is_ok()
                })
                .map_err(|_| Error::Worker)?;
            workers.0.push((cancel, worker));
        }
        Ok(())
    }
}

struct WorkerSocket {
    socket: TcpStream,
    cancelled: AtomicBool,
}

struct Workers(Vec<(Weak<WorkerSocket>, JoinHandle<bool>)>);

impl Workers {
    fn reap(&mut self, control: &Control) -> Result<(), Error> {
        for i in (0..self.0.len()).rev() {
            if self.0[i].1.is_finished() {
                let (_, worker) = self.0.swap_remove(i);
                control.report(if worker.join().map_err(|_| Error::Worker)? {
                    SessionOutcome::Closed
                } else {
                    SessionOutcome::Failed
                });
            }
        }
        Ok(())
    }

    fn cancel(&self) {
        for (socket, _) in &self.0 {
            if let Some(guard) = socket.upgrade() {
                guard.cancelled.store(true, Ordering::Release);
                let _ = guard.socket.shutdown(Shutdown::Both);
            }
        }
    }

    fn join(&mut self, control: &Control) -> Result<(), Error> {
        let mut result = Ok(());
        for (_, worker) in self.0.drain(..) {
            if worker.join().is_err() {
                result = Err(Error::Worker);
                control.report(SessionOutcome::Failed);
            } else {
                control.report(SessionOutcome::Cancelled);
            }
        }
        result
    }
}

impl Drop for Workers {
    fn drop(&mut self) {
        // Also wake every blocked socket on supervisor unwind.
        self.cancel();
        for (_, worker) in self.0.drain(..) {
            let _ = worker.join();
        }
    }
}

// A shutdown on a duplicate socket need not wake an already pending Winsock
// recv. Check the worker's stop flag between bounded waits, without restarting
// the header deadline or losing buffered bytes on a short timeout.
#[cfg(any(windows, test))]
fn serve_windows_probe(socket: TcpStream, cancelled: &AtomicBool) -> io::Result<()> {
    use crate::control::{Frame, Response, dispatch};
    use crate::transport::native::REQUEST_LIMIT;
    use std::io::{BufReader, Read};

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
                    return Err(ErrorKind::TimedOut.into());
                }
                self.socket
                    .set_read_timeout(Some(left.min(Duration::from_millis(200))))?;
                match self.socket.read(buf) {
                    Err(e) if matches!(e.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut) => {
                        continue;
                    }
                    result => return result,
                }
            }
            Ok(0)
        }
    }

    socket.set_write_timeout(Some(REQUEST_LIMIT))?;
    let mut input = BufReader::with_capacity(
        4096,
        ProbeReader {
            socket: &socket,
            cancelled,
            deadline: Instant::now(),
        },
    );
    let mut frame = Frame::default();
    while !cancelled.load(Ordering::Acquire) {
        input.get_mut().deadline = Instant::now() + REQUEST_LIMIT;
        let Some(bytes) = frame.read(&mut input)? else {
            break;
        };
        let response = dispatch(bytes);
        response.write_to(&socket)?;
        if matches!(response, Response::BadRequest) {
            break;
        }
    }
    Ok(())
}

#[test]
fn probe_cancels_even_when_socket_shutdown_does_not_wake_read() {
    use std::io::Read;
    let listener = TcpListener::bind((std::net::Ipv4Addr::LOCALHOST, 0)).unwrap();
    let mut peer = TcpStream::connect(listener.local_addr().unwrap()).unwrap();
    peer.set_read_timeout(Some(STOP_LIMIT)).unwrap();
    let socket = listener.accept().unwrap().0;
    let cancelled = Arc::new(AtomicBool::new(false));
    let flag = Arc::clone(&cancelled);
    let (done, result) = mpsc::sync_channel(1);
    let worker = thread::spawn(move || {
        let _ = done.send(serve_windows_probe(socket, &flag));
    });
    peer.write_all(b"OPT").unwrap();
    // A short cancellation check is not a framing timeout.
    assert!(matches!(
        result.recv_timeout(Duration::from_millis(350)),
        Err(mpsc::RecvTimeoutError::Timeout)
    ));
    peer.write_all(b"IONS * RTSP/1.0\r\nCSeq: 7\r\n\r\n")
        .unwrap();
    let expected = b"RTSP/1.0 200 OK\r\nCSeq: 7\r\nPublic: OPTIONS\r\nContent-Length: 0\r\n\r\n";
    let mut reply = vec![0; expected.len()];
    peer.read_exact(&mut reply).unwrap();
    assert_eq!(&reply, expected);
    // No socket shutdown or peer close to rescue a blocked read.
    cancelled.store(true, Ordering::Release);
    result.recv_timeout(STOP_LIMIT).unwrap().unwrap();
    worker.join().unwrap();
    assert_eq!(peer.read(&mut reply).unwrap(), 0);
}

#[cfg(all(test, unix))]
#[test]
fn shutdown_makes_idle_listener_poll_ready() {
    let listener = Listener::local(([127, 0, 0, 1], 0).into()).unwrap();
    let (tx, rx) = mpsc::sync_channel(1);
    let mut running = Running::spawn(
        listener.local_addr().unwrap(),
        Capabilities::OptionsOnly,
        move |control| {
            tx.send(control).unwrap();
            Ok(())
        },
    )
    .unwrap();
    // Observe readiness directly, without racing a scheduler against POLL.
    let control = rx.recv_timeout(STOP_LIMIT).unwrap();
    let mut fds = listener.input_fds(&control).unwrap();
    assert_eq!(poll(&mut fds, 0u16).unwrap(), 0);
    running.shutdown().unwrap();
    assert!(control.stopping());
    assert_eq!(poll(&mut fds, 0u16).unwrap(), 1);
    assert!(listener.accept().unwrap().is_none());
}

#[cfg(all(test, feature = "discovery", target_os = "macos"))]
#[test]
fn denied_local_network_access_is_explained() {
    const EHOSTUNREACH: i32 = 65;
    let err = io::Error::from_raw_os_error(EHOSTUNREACH);
    assert_eq!(advertise_error(err), Error::LanBlocked);
}
