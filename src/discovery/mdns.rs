use std::{
    io,
    net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr, SocketAddrV6},
    time::{Duration, Instant},
};

use mdns_sd::{
    DaemonEvent, DaemonStatus, IfKind, IfPredicate, Receiver, RecvTimeoutError, ServiceDaemon,
    ServiceInfo, UnregisterStatus,
};

use socket2::{Domain, Socket, Type};

use super::{Registrar, SERVICE_TYPE, Service, Txt, Withdrawal};

pub(super) struct Mdns<'a>(pub(super) Option<&'a super::NativeIdentity>);

pub(super) struct Registration {
    daemon: ServiceDaemon,
    name: String,
}

impl Service {
    fn matches(self, ip: IpAddr, index: Option<u32>) -> bool {
        ip == self.endpoint.ip() && index == Some(self.interface_index)
    }

    fn scope(self) -> IfKind {
        if self.endpoint.is_ipv4() {
            IfKind::IndexV4(self.interface_index)
        } else {
            IfKind::IndexV6(self.interface_index)
        }
    }
}

impl Mdns<'_> {
    fn record(&self, service: Service, txt: &Txt) -> io::Result<ServiceInfo> {
        let (name, hostname) = match self.0 {
            Some(identity) => (identity.name(), identity.host()),
            None => ("openplayd", "openplayd.local.".to_owned()),
        };
        let mut info = ServiceInfo::new(
            SERVICE_TYPE,
            name,
            &hostname,
            service.endpoint.ip(),
            service.endpoint.port(),
            txt,
        )
        .map_err(io::Error::other)?;
        info.set_interfaces(vec![service.scope()]);
        Ok(info)
    }
}

/// mdns-sd only traces failed sends, then still reports an announcement. macOS
/// fails them when Local Network access is denied, so send once ourselves.
fn check_multicast(service: Service) -> io::Result<()> {
    let group: SocketAddr = match service.endpoint.ip() {
        IpAddr::V4(_) => (Ipv4Addr::new(224, 0, 0, 251), 5353).into(),
        IpAddr::V6(_) => {
            let group = Ipv6Addr::new(0xff02, 0, 0, 0, 0, 0, 0, 0xfb);
            SocketAddrV6::new(group, 5353, 0, service.interface_index).into()
        }
    };
    let socket = Socket::new(Domain::for_address(group), Type::DGRAM, None)?;
    let mut source = service.endpoint;
    source.set_port(0);
    socket.bind(&source.into())?;
    match service.endpoint.ip() {
        IpAddr::V4(ip) => socket.set_multicast_if_v4(&ip)?,
        IpAddr::V6(_) => socket.set_multicast_if_v6(service.interface_index)?,
    }
    // A DNS header with no questions, which responders ignore.
    socket.send_to(&[0; 12], &group.into()).map(drop)
}

fn confirmed(name: &str, event: DaemonEvent) -> io::Result<bool> {
    match event {
        DaemonEvent::Announce(actual, _) => Ok(actual.eq_ignore_ascii_case(name)),
        DaemonEvent::Error(error) => Err(io::Error::other(error)),
        DaemonEvent::NameChange(_) => Err(io::Error::other("mDNS name conflict")),
        _ => Ok(false),
    }
}

fn receive<T>(channel: &Receiver<T>, deadline: Instant) -> io::Result<T> {
    let remaining = deadline
        .checked_duration_since(Instant::now())
        .ok_or(io::ErrorKind::TimedOut)?;
    channel
        .recv_timeout(remaining)
        .map_err(|error| match error {
            RecvTimeoutError::Timeout => {
                io::Error::new(io::ErrorKind::TimedOut, "mDNS response timed out")
            }
            RecvTimeoutError::Disconnected => {
                io::Error::new(io::ErrorKind::BrokenPipe, "mDNS daemon disconnected")
            }
        })
}

impl Registrar for Mdns<'_> {
    type Registration = Registration;

    fn register(&self, service: Service, txt: &Txt) -> io::Result<Registration> {
        check_multicast(service)?;
        let info = self.record(service, txt)?;
        let registration = Registration {
            name: info.get_fullname().to_owned(),
            daemon: ServiceDaemon::new().map_err(io::Error::other)?,
        };
        if let Err(error) = registration.publish(service, info) {
            // Even a timeout may leave a queued registration. Commands are FIFO.
            if let Err(cleanup) = registration.withdraw() {
                return Err(io::Error::new(
                    error.kind(),
                    format!("{error} (mDNS cleanup: {cleanup})"),
                ));
            }
            return Err(error);
        }
        Ok(registration)
    }
}

impl Registration {
    fn publish(&self, service: Service, info: ServiceInfo) -> io::Result<()> {
        let deadline = Instant::now() + Duration::from_secs(5);
        let events = self.daemon.monitor().map_err(io::Error::other)?;
        self.daemon
            .disable_interface(IfKind::All)
            .map_err(io::Error::other)?;
        self.daemon
            .enable_interface(IfKind::Predicate(IfPredicate::new(move |i| {
                service.matches(i.ip(), i.index)
            })))
            .map_err(io::Error::other)?;
        // These are queued commands. Verify the resulting membership before
        // submitting a record, including the case where joining multicast failed.
        let status = self.daemon.status().map_err(io::Error::other)?;
        let DaemonStatus::Running(state) = receive(&status, deadline)? else {
            return Err(io::ErrorKind::BrokenPipe.into());
        };
        let [interface] = state.enabled_intfs() else {
            return Err(io::ErrorKind::AddrNotAvailable.into());
        };
        let membership = match (interface.ipv4(), interface.ipv6()) {
            (Some(m), None) | (None, Some(m)) => m,
            _ => return Err(io::ErrorKind::AddrNotAvailable.into()),
        };
        if !membership.is_joined()
            || interface.index() != service.interface_index
            || membership.addrs() != [service.endpoint.ip()]
        {
            return Err(io::Error::new(
                io::ErrorKind::AddrNotAvailable,
                "mDNS interface unavailable",
            ));
        }
        self.daemon.register(info).map_err(io::Error::other)?;
        // register() only queues the command. Allow time for probing, but do not
        // reset the deadline when unrelated interface notifications arrive.
        while !confirmed(&self.name, receive(&events, deadline)?)? {}
        Ok(())
    }

    fn unregister(&self) -> io::Result<()> {
        let status = self
            .daemon
            .unregister(&self.name)
            .map_err(io::Error::other)?;
        match receive(&status, Instant::now() + Duration::from_secs(1))? {
            UnregisterStatus::OK => Ok(()),
            _ => Err(io::Error::other("mDNS registration not found")),
        }
    }
}

impl Withdrawal for Registration {
    fn withdraw(self) -> io::Result<()> {
        let result = self.unregister();
        // Always shut down the dedicated daemon, even if unregister failed.
        let status = self.daemon.shutdown().map_err(io::Error::other)?;
        match receive(&status, Instant::now() + Duration::from_secs(1))? {
            DaemonStatus::Shutdown => result,
            _ => Err(io::Error::other("mDNS daemon did not stop")),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn daemon_scope_pins_both_address_and_index() {
        let service = Service {
            endpoint: "192.0.2.1:7000".parse().unwrap(),
            interface_index: 7,
        };
        assert!(service.matches(service.endpoint.ip(), Some(7)));
        assert!(!service.matches(service.endpoint.ip(), Some(8)));
        assert!(!service.matches("192.0.2.2".parse().unwrap(), Some(7)));
        assert!(!service.matches(service.endpoint.ip(), None));
    }

    #[test]
    fn publishes_only_the_bound_endpoint_without_capability_claims() {
        for addr in ["192.0.2.1:49152", "[2001:db8::1]:7000"] {
            let endpoint = addr.parse().unwrap();
            let service = Service {
                endpoint,
                interface_index: 7,
            };
            let info = Mdns(None).record(service, &[]).unwrap();
            assert_eq!(info.get_fullname(), "openplayd._airplay._tcp.local.");
            assert_eq!(info.get_hostname(), "openplayd.local.");
            assert!(matches!(
                (endpoint.is_ipv4(), service.scope()),
                (true, IfKind::IndexV4(7)) | (false, IfKind::IndexV6(7))
            ));
            assert_eq!(info.get_type(), "_airplay._tcp.local.");
            assert_eq!(info.get_port(), endpoint.port());
            assert_eq!(info.get_addresses(), &[endpoint.ip()].into());
            assert!(!info.is_addr_auto());
            assert!(info.get_properties().is_empty());
        }
    }

    #[test]
    fn native_txt_reaches_the_wire_record_unchanged() {
        let service = Service {
            endpoint: "192.0.2.1:7000".parse().unwrap(),
            interface_index: 7,
        };
        let txt = [
            ("features", "0x0,0x14000".to_owned()),
            ("pk", "ab".repeat(32)),
        ];
        let mut identity = super::super::NativeIdentity::new(
            "02:00:00:00:00:AF",
            "11111111-1111-1111-1111-111111111111",
            [1; 32],
        )
        .unwrap();
        identity.name = "Café Lounge TV".into();
        let info = Mdns(Some(&identity)).record(service, &txt).unwrap();
        assert_eq!(info.get_fullname(), "Café Lounge TV._airplay._tcp.local.");
        assert_eq!(info.get_hostname(), "airplay-0200000000af.local.");
        assert_eq!(info.get_type(), "_airplay._tcp.local.");
        assert_eq!(info.get_properties().len(), txt.len());
        for (key, value) in &txt {
            assert_eq!(info.get_property_val_str(key), Some(value.as_str()));
        }
    }

    #[test]
    fn an_address_this_host_lacks_fails_the_check() {
        for addr in ["192.0.2.1:7000", "[2001:db8::1]:7000"] {
            let service = Service {
                endpoint: addr.parse().unwrap(),
                interface_index: 7,
            };
            assert!(check_multicast(service).is_err());
        }
    }

    #[test]
    fn name_conflict_never_accepts_a_renamed_instance() {
        let name = "Lounge TV._airplay._tcp.local.";
        let conflict = mdns_sd::DnsNameChange {
            original: name.into(),
            new_name: "Lounge TV (2)._airplay._tcp.local.".into(),
            rr_type: mdns_sd::RRType::SRV,
            intf_name: "test".into(),
        };
        assert!(confirmed(name, DaemonEvent::NameChange(conflict)).is_err());
    }

    #[test]
    fn only_matching_announcement_confirms_registration() {
        let name = "openplayd._airplay._tcp.local.";
        let announce = |s: &str| DaemonEvent::Announce(s.into(), String::new());
        assert!(!confirmed(name, announce("other")).unwrap());
        assert!(confirmed(name, announce(name)).unwrap());
        assert!(confirmed(name, DaemonEvent::Error(mdns_sd::Error::Again)).is_err());
    }
}
