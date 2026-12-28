//! A one-shot offline exercise. No multicast, external advertiser or media.
use openplayd::access::{Error, Registrar, Resolved, Role, Service};
use std::{
    net::{Ipv4Addr, TcpListener, UdpSocket},
    path::PathBuf,
};

enum Socket {
    Tcp(TcpListener),
    Udp(UdpSocket),
}
fn bind(role: Role, port: u16) -> Result<(u16, Socket), Error> {
    let addr = (Ipv4Addr::LOCALHOST, port);
    let socket = if role.is_tcp() {
        Socket::Tcp(TcpListener::bind(addr).map_err(|_| Error::Bind)?)
    } else {
        Socket::Udp(UdpSocket::bind(addr).map_err(|_| Error::Bind)?)
    };
    let local = match &socket {
        Socket::Tcp(s) => s.local_addr(),
        Socket::Udp(s) => s.local_addr(),
    }
    .map_err(|_| Error::Bind)?;
    Ok((local.port(), socket))
}

struct Offline(Option<PathBuf>);
impl Registrar for Offline {
    type Registration = Service;
    #[cfg(unix)]
    type Beacon = openplayd::access::Beacon;
    #[cfg(not(unix))]
    type Beacon = ();

    fn register(&mut self, record: Service) -> Result<Service, Error> {
        Ok(record)
    }
    #[cfg(unix)]
    fn handoff(&mut self, port: u16) -> Result<Self::Beacon, Error> {
        use std::os::unix::ffi::OsStrExt;
        let path = self.0.as_deref().ok_or(Error::Beacon)?;
        let name = std::env::args_os().next().ok_or(Error::Beacon)?;
        Self::Beacon::create(path, port, std::process::id(), name.as_bytes())
    }
    #[cfg(not(unix))]
    fn handoff(&mut self, _: u16) -> Result<Self::Beacon, Error> {
        Err(Error::Beacon)
    }
}

pub(super) fn run(resolved: Resolved, beacon: Option<PathBuf>) -> Result<(), Error> {
    let mut offline = Offline(beacon);
    let active = resolved.start(bind, &mut offline, 0)?;
    if !active.dns_sd_available() {
        return Err(Error::Discovery);
    }
    if offline.0.is_some() {
        eprintln!("openplayd: simulated discovery with temporary beacon handoff");
    } else {
        eprintln!("openplayd: simulated discovery only");
    }
    Ok(())
}
