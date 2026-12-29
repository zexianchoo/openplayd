//! T2 uses documentation addresses for selection and loopback for real TCP.
//! Only the private, post-validation listener seam accepts loopback.
use super::*;
use std::{
    cell::{Cell, RefCell},
    io::{Read, Write},
    net::{Shutdown, TcpListener, TcpStream},
    thread,
    time::{Duration, Instant},
};

fn loopback() -> SocketAddr {
    ([127, 0, 0, 1], 0).into()
}

/// Another test can briefly be given the freed port, so this tries for a while.
fn assert_released(endpoint: SocketAddr) {
    let free = (0..100).any(|_| {
        let bound = TcpListener::bind(endpoint).is_ok();
        if !bound {
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
        bound
    });
    assert!(free, "the listener stayed open");
}

#[test]
fn default_defers_to_local_listener_and_lan_requires_both_options() {
    let lan = "192.0.2.8:0".parse().unwrap();
    assert!(AdvertisedListener::bind(false, None).unwrap().is_none());
    assert!(requested(false, Some(lan)).is_err());
    assert!(requested(true, None).is_err());
    assert_eq!(requested(true, Some(lan)).unwrap(), Some(lan));
    for unsafe_addr in [
        "0.0.0.0:7000",
        "127.0.0.2:7000",
        "224.0.0.251:5353",
        "255.255.255.255:1",
        "[::]:1",
        "[::1]:7000",
        "[::ffff:127.0.0.1]:7000",
        "[ff02::fb]:5353",
    ] {
        assert!(
            requested(true, Some(unsafe_addr.parse().unwrap())).is_err(),
            "{unsafe_addr}"
        );
    }
}

#[test]
fn only_one_matching_local_interface_is_eligible() {
    let addr: SocketAddr = "192.0.2.8:7000".parse().unwrap();
    let other = ("192.0.2.9".parse().unwrap(), Some(1));
    let local = (addr.ip(), Some(7));
    assert_eq!(select(addr, [other, local]).unwrap(), 7);
    assert!(select(addr, [other]).is_err());
    assert!(select(addr, [local, (addr.ip(), Some(9))]).is_err());
    assert!(select(addr, [(addr.ip(), None)]).is_err());
    assert!(select(addr, [(addr.ip(), Some(0))]).is_err());

    let v6: SocketAddr = "[fe80::8%7]:0".parse().unwrap();
    assert_eq!(select(v6, [(v6.ip(), Some(7))]).unwrap(), 7);
    assert!(select(v6, [(v6.ip(), Some(8))]).is_err());
    assert!(requested(true, Some("[fe80::8]:0".parse().unwrap())).is_err());
}

#[derive(Default)]
struct Fake {
    registrations: RefCell<Vec<Service>>,
    txt: RefCell<Vec<(&'static str, String)>>,
    withdrawals: Cell<usize>,
    registration_error: Option<io::ErrorKind>,
    fail_withdrawal: bool,
}

struct Ticket<'a>(&'a Fake, SocketAddr);

fn assert_bound(endpoint: SocketAddr) {
    assert!(endpoint.ip().is_loopback());
    assert_ne!(endpoint.port(), 0);
    assert_eq!(
        TcpListener::bind(endpoint).unwrap_err().kind(),
        io::ErrorKind::AddrInUse
    );
}

impl<'a> Registrar for &'a Fake {
    type Registration = Ticket<'a>;

    fn register(&self, service: Service, txt: &Txt) -> io::Result<Ticket<'a>> {
        assert_bound(service.endpoint);
        *self.txt.borrow_mut() = txt.to_vec();
        self.registrations.borrow_mut().push(service);
        if let Some(kind) = self.registration_error {
            return Err(kind.into());
        }
        Ok(Ticket(self, service.endpoint))
    }
}

impl Withdrawal for Ticket<'_> {
    fn withdraw(self) -> io::Result<()> {
        assert_bound(self.1);
        self.0.withdrawals.set(self.0.withdrawals.get() + 1);
        if self.0.fail_withdrawal {
            return Err(io::Error::other("synthetic withdrawal failure"));
        }
        Ok(())
    }
}

#[test]
fn occupied_port_and_missing_interface_never_reach_registrar() {
    let fake = Fake::default();
    let occupied = TcpListener::bind(loopback()).unwrap();
    let addr = occupied.local_addr().unwrap();
    let result = Bound::start(addr, &[], |_| Ok(7), &fake);
    assert!(matches!(result, Err(e) if e.kind() == io::ErrorKind::AddrInUse));
    let result = Bound::start(
        addr,
        &[],
        |_| Err(io::ErrorKind::AddrNotAvailable.into()),
        &fake,
    );
    assert!(matches!(result, Err(e) if e.kind() == io::ErrorKind::AddrNotAvailable));
    assert!(fake.registrations.borrow().is_empty());
}

#[test]
fn changes_during_startup_abort_without_switching_interfaces() {
    for (change_at, registrations) in [(2, 0), (3, 1)] {
        let fake = Fake::default();
        let lookups = Cell::new(0);
        let result = Bound::start(
            loopback(),
            &[],
            |_| {
                lookups.set(lookups.get() + 1);
                Ok(if lookups.get() < change_at { 7 } else { 9 })
            },
            &fake,
        );
        assert!(matches!(result, Err(e) if e.kind() == io::ErrorKind::AddrNotAvailable));
        assert_eq!(fake.registrations.borrow().len(), registrations);
        assert_eq!(fake.withdrawals.get(), registrations);
    }
}

#[test]
fn registration_failure_preserves_error_and_closes_bound_port() {
    for kind in [
        io::ErrorKind::PermissionDenied,
        io::ErrorKind::HostUnreachable,
    ] {
        let fake = Fake {
            registration_error: Some(kind),
            ..Fake::default()
        };
        let result = Bound::start(loopback(), &[], |_| Ok(7), &fake);
        assert!(matches!(result, Err(e) if e.kind() == kind));
        assert_eq!(fake.registrations.borrow().len(), 1);
        assert_released(fake.registrations.borrow()[0].endpoint);
        assert_eq!(fake.withdrawals.get(), 0);
    }
}

#[test]
fn actual_port_answers_options_and_withdraws_once_before_close() {
    let fake = Fake::default();
    let mut bound = Bound::start(loopback(), &[], |_| Ok(7), &fake).unwrap();
    let endpoint = bound.listener().unwrap().local_addr().unwrap();
    assert_eq!(
        *fake.registrations.borrow(),
        [Service {
            endpoint,
            interface_index: 7
        }]
    );
    bound.check_interface(|_| Ok(7)).unwrap();
    assert_eq!(
        bound.accept().unwrap_err().kind(),
        io::ErrorKind::WouldBlock
    );
    let mut client = TcpStream::connect_timeout(&endpoint, Duration::from_secs(3)).unwrap();
    client
        .set_read_timeout(Some(Duration::from_secs(3)))
        .unwrap();
    // A completed client connect need not be visible to nonblocking accept yet.
    let deadline = Instant::now() + Duration::from_secs(3);
    let stream = loop {
        match bound.accept() {
            Ok((stream, _)) => break stream,
            Err(e) if e.kind() == io::ErrorKind::WouldBlock && Instant::now() < deadline => {
                thread::yield_now();
            }
            Err(e) => panic!("loopback accept: {e}"),
        }
    };
    let worker = thread::spawn(move || crate::serve(stream));
    client
        .write_all(b"OPTIONS * RTSP/1.0\r\nCSeq: 07\r\n\r\n")
        .unwrap();
    client.shutdown(Shutdown::Write).unwrap();
    let mut response = String::new();
    client.read_to_string(&mut response).unwrap();
    worker.join().unwrap().unwrap();
    assert_eq!(
        response,
        "RTSP/1.0 200 OK\r\nCSeq: 07\r\nPublic: OPTIONS\r\nContent-Length: 0\r\n\r\n"
    );
    assert_eq!(fake.withdrawals.get(), 0);
    bound.shutdown().unwrap();
    bound.shutdown().unwrap();
    drop(bound);
    assert_eq!(fake.withdrawals.get(), 1);
}

#[test]
fn interface_change_or_enumeration_failure_stops_without_republishing() {
    for fresh in [Ok(9), Err(io::ErrorKind::AddrNotAvailable.into())] {
        let fake = Fake::default();
        let mut bound = Bound::start(loopback(), &[], |_| Ok(7), &fake).unwrap();
        assert!(bound.check_interface(|_| fresh).is_err());
        assert!(bound.listener().is_err());
        assert_eq!(fake.registrations.borrow().len(), 1);
        assert_eq!(fake.withdrawals.get(), 1);
        assert_released(fake.registrations.borrow()[0].endpoint);
    }
}

#[test]
fn drop_and_fallible_shutdown_both_release_the_listener() {
    for fail in [false, true] {
        let fake = Fake {
            fail_withdrawal: fail,
            ..Fake::default()
        };
        let mut bound = Bound::start(loopback(), &[], |_| Ok(7), &fake).unwrap();
        if fail {
            assert!(bound.shutdown().is_err());
            assert!(bound.listener().is_err());
        }
        drop(bound);
        assert_eq!(fake.withdrawals.get(), 1);
        assert_released(fake.registrations.borrow()[0].endpoint);
    }
}

const DEVICE_ID: &str = "02:00:5E:00:53:01";
const PAIRING_ID: &str = "00000000-0000-4000-8000-000000000001";

fn identity() -> NativeIdentity {
    NativeIdentity::new(DEVICE_ID, PAIRING_ID, [0xab; 32]).unwrap()
}

#[test]
fn native_record_claims_pairing_and_nothing_else() {
    let fake = Fake::default();
    let txt = identity().txt();
    let mut bound = Bound::start(loopback(), &txt, |_| Ok(7), &fake).unwrap();
    // One _airplay._tcp registration. _raop._tcp only describes audio.
    assert_eq!(fake.registrations.borrow().len(), 1);
    assert_eq!(
        *fake.txt.borrow(),
        [
            ("deviceid", DEVICE_ID.to_owned()),
            ("features", "0x0,0x14000".to_owned()),
            ("flags", "0x208".to_owned()),
            ("model", "openplayd".to_owned()),
            ("pi", PAIRING_ID.to_owned()),
            ("pk", "ab".repeat(32)),
            ("protovers", "1.1".to_owned()),
            ("psi", PAIRING_ID.to_owned()),
            ("srcvers", "366.0".to_owned()),
        ]
    );
    // Video, photo, screen, audio, formats, FairPlay/RSA/MFi authentication,
    // unified RAOP info, media control, buffered audio and PTP.
    for bit in [
        0, 1, 7, 9, 11, 12, 14, 18, 19, 20, 21, 23, 26, 30, 38, 40, 41,
    ] {
        assert_eq!(native::FEATURES >> bit & 1, 0, "feature bit {bit}");
    }
    bound.shutdown().unwrap();
    assert_eq!(fake.withdrawals.get(), 1);
}

#[test]
fn plain_discovery_publishes_no_native_identity() {
    let fake = Fake::default();
    let _bound = Bound::start(loopback(), &[], |_| Ok(7), &fake).unwrap();
    assert!(fake.txt.borrow().is_empty());
}

#[test]
fn native_mode_without_a_provider_fails_before_binding() {
    // The occupied port would report AddrInUse if startup got as far as bind.
    let occupied = TcpListener::bind(loopback()).unwrap();
    for addr in [
        occupied.local_addr().unwrap(),
        "192.0.2.8:0".parse().unwrap(),
    ] {
        let result = AdvertisedListener::bind_native(addr, None);
        assert!(matches!(result, Err(e) if e.kind() == io::ErrorKind::Unsupported));
    }
}

#[test]
fn native_mode_needs_a_specific_lan_address() {
    for addr in ["0.0.0.0:0", "127.0.0.1:0", "[::1]:0", "[fe80::8]:0"] {
        let result = AdvertisedListener::bind_native(addr.parse().unwrap(), Some(identity()));
        assert!(matches!(result, Err(e) if e.kind() == io::ErrorKind::InvalidInput));
    }
}

#[test]
fn provider_loss_withdraws_once_and_closes_the_listener() {
    for fail in [false, true] {
        let fake = Fake {
            fail_withdrawal: fail,
            ..Fake::default()
        };
        let mut bound = Bound::start(loopback(), &identity().txt(), |_| Ok(7), &fake).unwrap();
        bound.require_provider(true).unwrap();
        assert_eq!(fake.withdrawals.get(), 0);
        let error = bound.require_provider(false).unwrap_err();
        assert_eq!(error.kind() == io::ErrorKind::Unsupported, !fail);
        assert!(bound.accept().is_err());
        // A provider that comes back cannot revive the withdrawn service.
        assert!(bound.require_provider(true).is_err());
        drop(bound);
        assert_eq!(fake.withdrawals.get(), 1);
        assert_eq!(fake.registrations.borrow().len(), 1);
        assert_released(fake.registrations.borrow()[0].endpoint);
    }
}

#[test]
fn malformed_identities_are_rejected() {
    let key = [0xab; 32];
    for device in [
        "",
        "02:00:5E:00:53",
        "02:00:5e:00:53:01",
        "02-00-5E-00-53-01",
        "02:00:5E:00:53:01:",
        "02:00:5E:00:53:0G",
    ] {
        assert!(NativeIdentity::new(device, PAIRING_ID, key).is_err());
    }
    for pairing in [
        "",
        "marker",
        &PAIRING_ID[1..],
        &PAIRING_ID.replace('-', "0"),
    ] {
        assert!(NativeIdentity::new(DEVICE_ID, pairing, key).is_err());
    }
    assert!(NativeIdentity::new(DEVICE_ID, PAIRING_ID, [0; 32]).is_err());
}
