//! Opt-in DNS-SD for the control listener, independent of the RTSP protocol.
mod mdns;
pub mod native;

use native::NativeIdentity;

use std::{
    io,
    net::{IpAddr, SocketAddr, TcpListener, TcpStream},
};

const SERVICE_TYPE: &str = "_airplay._tcp.local.";

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
struct Service {
    endpoint: SocketAddr,
    interface_index: u32,
}

type Txt = [(&'static str, String)];

trait Registrar {
    type Registration: Withdrawal;
    fn register(&self, service: Service, txt: &Txt) -> io::Result<Self::Registration>;
}

trait Withdrawal {
    fn withdraw(self) -> io::Result<()>;
}

/// One opt-in listener. Keep this owner in the accept loop, not in client threads.
pub struct AdvertisedListener(Bound<mdns::Registration>);

impl AdvertisedListener {
    /// Pass the explicit `--advertise` and `--bind` values, before applying defaults.
    /// Neither option means the caller should use its ordinary loopback listener.
    /// Both options enable real multicast. Never fall back to another interface.
    pub fn bind(advertise: bool, bind: Option<SocketAddr>) -> io::Result<Option<Self>> {
        let Some(addr) = requested(advertise, bind)? else {
            return Ok(None);
        };
        Bound::start(addr, &[], local_index, mdns::Mdns(None)).map(|bound| Some(Self(bound)))
    }

    /// Advertise native pairing on one explicit interface. Pass `None` when the
    /// build, provider or wire contract is missing: that fails with
    /// `Unsupported` before any socket or record exists. Enables real multicast.
    pub fn bind_native(addr: SocketAddr, provider: Option<NativeIdentity>) -> io::Result<Self> {
        let identity = provider.ok_or_else(unavailable)?;
        if let Some(addr) = requested(true, Some(addr))? {
            return Bound::start(
                addr,
                &identity.txt(),
                local_index,
                mdns::Mdns(Some(&identity)),
            )
            .map(Self);
        }
        Err(io::ErrorKind::InvalidInput.into())
    }

    /// Call before each accept in native mode. Losing the provider withdraws the
    /// record, closes the listener and returns `Unsupported`. It never resumes.
    pub fn require_provider(&mut self, available: bool) -> io::Result<()> {
        self.0.require_provider(available)
    }

    pub fn local_addr(&self) -> io::Result<SocketAddr> {
        self.0.listener()?.local_addr()
    }

    #[cfg(unix)]
    pub(crate) fn listener(&self) -> io::Result<&TcpListener> {
        self.0.listener()
    }

    /// Nonblocking accept. Accepted streams use blocking I/O for the RTSP worker.
    pub fn accept(&self) -> io::Result<(TcpStream, SocketAddr)> {
        self.0.accept()
    }

    /// Call periodically, including when idle. An interface change closes the listener.
    pub fn check_interface(&mut self) -> io::Result<()> {
        self.0.check_interface(local_index)
    }

    /// Withdraw before closing. Drop is a fallback that cannot report failure.
    pub fn shutdown(&mut self) -> io::Result<()> {
        self.0.shutdown()
    }
}

fn unavailable() -> io::Error {
    io::Error::new(
        io::ErrorKind::Unsupported,
        "native pairing provider unavailable",
    )
}

pub(crate) fn requested(
    advertise: bool,
    bind: Option<SocketAddr>,
) -> io::Result<Option<SocketAddr>> {
    let addr = match (advertise, bind) {
        (false, None) => return Ok(None),
        (true, Some(addr)) => addr,
        _ => {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "use --advertise and --bind together",
            ));
        }
    };
    let ip = addr.ip();
    if ip.is_unspecified()
        || ip.is_loopback()
        || ip.is_multicast()
        || matches!(addr, SocketAddr::V4(v4) if v4.ip().is_broadcast())
        || matches!(addr, SocketAddr::V6(v6) if v6.ip().to_ipv4_mapped().is_some()
            || (v6.ip().is_unicast_link_local() && v6.scope_id() == 0))
    {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "expected a specific LAN address",
        ));
    }
    Ok(Some(addr))
}

fn local_index(addr: SocketAddr) -> io::Result<u32> {
    let interfaces = if_addrs::get_if_addrs()?;
    select(
        addr,
        interfaces
            .iter()
            .filter(|i| i.is_oper_up() && !i.is_p2p() && !i.is_loopback())
            .map(|i| (i.ip(), i.index)),
    )
}

fn select(
    addr: SocketAddr,
    interfaces: impl IntoIterator<Item = (IpAddr, Option<u32>)>,
) -> io::Result<u32> {
    let scope = match addr {
        SocketAddr::V6(v6) => v6.scope_id(),
        SocketAddr::V4(_) => 0,
    };
    let mut matches = interfaces
        .into_iter()
        .filter(|&(ip, index)| ip == addr.ip() && (scope == 0 || index == Some(scope)));
    match matches.next() {
        Some((_, Some(index))) if index != 0 && matches.next().is_none() => Ok(index),
        _ => Err(io::Error::new(
            io::ErrorKind::AddrNotAvailable,
            "expected one active LAN interface for --bind",
        )),
    }
}

struct Bound<R: Withdrawal> {
    service: Service,
    active: Option<(TcpListener, R)>,
}

impl<R: Withdrawal> Bound<R> {
    fn start(
        addr: SocketAddr,
        txt: &Txt,
        lookup: impl Fn(SocketAddr) -> io::Result<u32>,
        registrar: impl Registrar<Registration = R>,
    ) -> io::Result<Self> {
        let interface_index = lookup(addr)?;
        let listener = TcpListener::bind(addr)?;
        listener.set_nonblocking(true)?;
        let endpoint = listener.local_addr()?;
        if endpoint.ip() != addr.ip() || lookup(endpoint)? != interface_index {
            return Err(io::ErrorKind::AddrNotAvailable.into());
        }
        let service = Service {
            endpoint,
            interface_index,
        };
        let registration = registrar.register(service, txt)?;
        let mut bound = Self {
            service,
            active: Some((listener, registration)),
        };
        // Registration can take time while DNS-SD probes for name conflicts.
        bound.check_interface(lookup)?;
        Ok(bound)
    }

    fn listener(&self) -> io::Result<&TcpListener> {
        self.active
            .as_ref()
            .map(|(listener, _)| listener)
            .ok_or_else(|| io::ErrorKind::NotConnected.into())
    }

    fn accept(&self) -> io::Result<(TcpStream, SocketAddr)> {
        let (stream, peer) = self.listener()?.accept()?;
        stream.set_nonblocking(false)?;
        Ok((stream, peer))
    }

    fn check_interface(
        &mut self,
        lookup: impl FnOnce(SocketAddr) -> io::Result<u32>,
    ) -> io::Result<()> {
        self.listener()?;
        let failure = match lookup(self.service.endpoint) {
            Ok(index) if index == self.service.interface_index => return Ok(()),
            Ok(_) => io::ErrorKind::AddrNotAvailable.into(),
            Err(error) => error,
        };
        self.shutdown()?;
        Err(failure)
    }

    fn require_provider(&mut self, available: bool) -> io::Result<()> {
        self.listener()?;
        if available {
            return Ok(());
        }
        self.shutdown()?;
        Err(unavailable())
    }

    fn shutdown(&mut self) -> io::Result<()> {
        if let Some((listener, registration)) = self.active.take() {
            let result = registration.withdraw();
            drop(listener);
            return result;
        }
        Ok(())
    }
}

impl<R: Withdrawal> Drop for Bound<R> {
    fn drop(&mut self) {
        let _ = self.shutdown();
    }
}

#[cfg(test)]
mod tests;
