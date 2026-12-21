use std::{
    io::{self, Write},
    net::SocketAddr,
};

// Keep raw arguments, sender data and OS error text out of the logging API.
pub enum Event {
    Listening(SocketAddr),
    Usage,
    PortInUse,
    BindFailed,
    ListenerFailed,
    WorkerFailed,
    ConnectionFailed,
    SignalFailed,
    #[cfg(feature = "discovery")]
    DiscoveryFailed,
    #[cfg(feature = "discovery")]
    InterfaceFailed,
    #[cfg(feature = "discovery")]
    WithdrawalFailed,
}

pub fn stderr(event: Event) {
    let mut output = io::stderr().lock();
    let message = match event {
        Event::Listening(addr) => {
            let _ = writeln!(output, "openplayd: RTSP on {addr}");
            return;
        }
        Event::Usage => "usage: openplayd [--port PORT]",
        Event::PortInUse => "port in use",
        Event::BindFailed => "cannot bind loopback listener",
        Event::ListenerFailed => "listener failed",
        Event::WorkerFailed => "cannot start connection worker",
        Event::ConnectionFailed => "RTSP connection failed",
        Event::SignalFailed => "cannot install Ctrl+C handler",
        #[cfg(feature = "discovery")]
        Event::DiscoveryFailed => "cannot start advertised listener",
        #[cfg(feature = "discovery")]
        Event::InterfaceFailed => "advertised interface unavailable",
        #[cfg(feature = "discovery")]
        Event::WithdrawalFailed => "service withdrawal failed",
    };
    let _ = writeln!(output, "openplayd: {message}");
}
