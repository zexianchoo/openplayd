//! Independent callers, synthetic identity inputs and isolated endpoint leases.
use openplayd::access::{Device, DeviceId, Error, IdentityPolicy, Ports, Role, Transport};
use std::{cell::RefCell, collections::HashSet};

#[test]
fn identity_sources_are_explicit_and_bounded() {
    let mac: DeviceId = "00:01:02:03:04:af".parse().unwrap();
    let mut policy = IdentityPolicy::default();
    let identity = policy
        .resolve(Some("host"), Some(mac), || panic!())
        .unwrap();
    assert_eq!(identity.name(), "UxPlay@host");
    assert_eq!(identity.device_id().colon(), "00:01:02:03:04:AF");
    assert!(policy.resolve(None, None, || panic!()).is_err());
    policy.append_hostname = false;
    policy.name = "Café".into();
    for interface in [None, Some(mac)] {
        if interface.is_some() {
            policy.device = Device::Random;
        }
        let id = policy.resolve(None, interface, || Ok([255; 6])).unwrap();
        assert_eq!(id.name(), "Café");
        assert_eq!(id.device_id().compact(), "FEFFFFFFFFFF");
    }
    assert!(policy.resolve(None, None, || Err(Error::Identity)).is_err());
    policy.device = Device::Fixed(mac);
    assert!(policy.resolve(None, None, || panic!()).unwrap().device_id() == mac);
    for name in ["", "   ", "line\n", &"x".repeat(51)] {
        policy.name = name.into();
        assert!(policy.resolve(None, Some(mac), || panic!()).is_err());
    }
    for id in [
        "a:b:c:d:e:f",
        "01:02:03:04:05",
        "11-22-33-44-55-66",
        "11:22:33:44:55:+1",
        "é:22:33:44:55:66",
    ] {
        assert!(id.parse::<DeviceId>().is_err());
    }
}

#[test]
fn explicit_slots_override_only_the_named_transport() {
    assert_eq!(Ports::default().tcp(), [0; 3]);
    assert_eq!(Ports::legacy().tcp(), [7100, 7000, 7001]);
    assert_eq!(Ports::legacy().udp(), [7011, 6001, 6000]);
    let mut ports = Ports::default();
    ports.set(Transport::Both, &[8000]).unwrap();
    ports.set(Transport::Udp, &[9000, 9010]).unwrap();
    assert_eq!(ports.tcp(), [8000, 8001, 8002]);
    assert_eq!(ports.udp(), [9000, 9010, 9011]);
    for invalid in [
        &[][..],
        &[1023],
        &[65534],
        &[2048, 2048],
        &[2048, 2047],
        &[2048; 4],
    ] {
        assert_eq!(ports.set(Transport::Tcp, invalid), Err(Error::Ports));
    }
    let mut calls = vec![];
    ports
        .bind(|role, port| {
            calls.push((role, port));
            Ok((port, ()))
        })
        .unwrap();
    assert_eq!(
        calls,
        [
            (Role::Mirror, 8000),
            (Role::Control, 8001),
            (Role::Timing, 9000),
            (Role::AudioControl, 9010),
            (Role::AudioData, 9011)
        ]
    );
    assert!(ports.bind(|_, p| Ok((p + 1, ()))).is_err());
    assert!(Ports::default().bind(|_, _| Ok((2000, ()))).is_err());
}

#[test]
fn conflict_rolls_back_only_the_new_instance() {
    type Key = (bool, u16);
    struct Lease<'a>(&'a RefCell<HashSet<Key>>, Key);
    impl Drop for Lease<'_> {
        fn drop(&mut self) {
            assert!(self.0.borrow_mut().remove(&self.1));
        }
    }
    let live = RefCell::new(HashSet::new());
    let start = |base| {
        let mut plan = Ports::default();
        plan.set(Transport::Both, &[base]).unwrap();
        plan.bind(|role, port| {
            let key = (role.is_tcp(), port);
            if !live.borrow_mut().insert(key) {
                return Err(Error::Bind);
            }
            Ok((port, Lease(&live, key)))
        })
    };
    let first = start(8000).unwrap();
    let second = start(9000).unwrap();
    assert!(start(7999).is_err());
    assert_eq!(live.borrow().len(), 10);
    drop(first);
    assert_eq!(second.control.port(), 9001);
    assert_eq!(live.borrow().len(), 5);
    drop(second);
    assert!(live.borrow().is_empty());
}
mod admission {
    use super::Error;
    use openplayd::access::{Admission, Challenge, Connection};
    use std::{cell::Cell, time::Duration};
    #[derive(Default)]
    struct Provider {
        id: String,
        enrolled: bool,
        revoked: bool,
        rejected: bool,
        expire: bool,
        writes: usize,
        proofs: usize,
        returns: usize,
        draws: Cell<u16>,
        displays: Cell<usize>,
        grants: usize,
        now: Cell<Duration>,
    }
    struct Proof;
    impl Connection for &mut Provider {
        type Proof = Proof;
        type Grant = ();
        fn device_id(&self) -> &str {
            &self.id
        }
        fn now(&self) -> Duration {
            self.now.get()
        }
        fn verify(&mut self, _: Duration) -> Result<Option<Proof>, Error> {
            self.returns += 1;
            if self.revoked {
                return Err(Error::Denied);
            }
            Ok(self.enrolled.then_some(Proof))
        }
        fn prove(&mut self, kind: Challenge, secret: &str, _: Duration) -> Result<Proof, Error> {
            assert!(matches!(kind, Challenge::Pin | Challenge::Password));
            assert!(secret.len() >= 4);
            self.proofs += 1;
            if self.expire {
                self.now.set(Duration::from_secs(300));
            }
            if self.rejected {
                Err(Error::Denied)
            } else {
                Ok(Proof)
            }
        }
        fn commit(self, _: Proof, enroll: bool, _: Duration) -> Result<(), Error> {
            if enroll {
                self.enrolled = true;
                self.writes += 1;
            }
            self.grants += 1;
            Ok(())
        }
    }
    impl Provider {
        fn connect(&mut self, policy: &Admission, sender: &str) -> Result<(), Error> {
            let draws = self.draws.clone();
            let displays = self.displays.clone();
            self.id = sender.to_owned();
            let result = policy.authorize(
                &mut *self,
                || {
                    draws.set(draws.get() + 1);
                    Ok(draws.get())
                },
                |code| {
                    displays.set(displays.get() + 1);
                    assert!(code.len() == 4 && code.ends_with(&draws.get().to_string()));
                    Ok(())
                },
            );
            self.draws = draws;
            self.displays = displays;
            result
        }
    }
    #[test]
    fn enrollment_is_not_a_password_and_default_still_needs_proof() {
        for fixed in [false, true] {
            let mut provider = Provider::default();
            let mut policy = Admission::default();
            assert!(provider.connect(&policy, "a").is_err());
            for _restart in 0..2 {
                policy = Admission::default();
                policy.password(None).unwrap();
                policy.pin(fixed.then_some(0)).unwrap();
                provider.connect(&policy, "a").unwrap();
            }
            assert_eq!(
                (provider.proofs, provider.writes, provider.grants),
                (1, 1, 2)
            );
            policy.password(fixed.then_some("synthetic")).unwrap();
            for _ in 0..2 {
                provider.connect(&policy, "a").unwrap();
            }
            assert_eq!(
                (provider.proofs, provider.writes, provider.grants),
                (3, 1, 4)
            );
            let generated = if fixed { 0 } else { 3 };
            assert_eq!(provider.draws.get(), generated);
            assert_eq!(provider.displays.get(), generated as usize);
        }
    }
    #[test]
    fn exact_filters_precede_even_returning_trust() {
        let mut provider = Provider {
            enrolled: true,
            ..Default::default()
        };
        let mut policy = Admission::default();
        policy.allow("a").unwrap();
        policy.block("a").unwrap();
        policy.allow("b").unwrap();
        policy.restrict = true;
        for sender in ["a", "B", "missing"] {
            assert!(provider.connect(&policy, sender).is_err());
        }
        assert_eq!((provider.returns, provider.grants), (0, 0));
        policy.restrict = false;
        provider.connect(&policy, "B").unwrap();
        assert!(provider.connect(&policy, "a").is_err());
        assert_eq!((provider.returns, provider.grants), (1, 1));
    }
    #[test]
    fn no_writes_or_grants_on_failure() {
        let mut policy = Admission::default();
        assert!(policy.password(Some("abc")).is_err());
        assert!(policy.pin(Some(10000)).is_err());
        assert!(policy.allow("").is_err());
        for _ in 0..64 {
            policy.block("x").unwrap();
        }
        assert!(policy.block("x").is_err());
        policy.pin(None).unwrap();
        for mut provider in [
            Provider {
                expire: true,
                ..Default::default()
            },
            Provider {
                rejected: true,
                ..Default::default()
            },
            Provider {
                enrolled: true,
                revoked: true,
                ..Default::default()
            },
        ] {
            assert!(provider.connect(&policy, "a").is_err());
            assert_eq!((provider.grants, provider.writes), (0, 0));
        }
    }
}
mod discovery {
    use super::*;
    use openplayd::access::{Discovery, Registrar, Service, Settings};
    use std::{cell::Cell, rc::Rc};

    struct Guard(Rc<Cell<usize>>);
    impl Guard {
        fn new(count: &Rc<Cell<usize>>) -> Self {
            count.set(count.get() + 1);
            Self(count.clone())
        }
    }
    impl Drop for Guard {
        fn drop(&mut self) {
            self.0.set(self.0.get() - 1);
        }
    }
    #[derive(Default)]
    struct Fake {
        records: Vec<Service>,
        live: Rc<Cell<usize>>,
        handoffs: Rc<Cell<usize>>,
        fail: Option<(usize, Error)>,
        no_file: bool,
    }
    impl Registrar for Fake {
        type Registration = Guard;
        type Beacon = Guard;
        fn register(&mut self, service: Service) -> Result<Guard, Error> {
            self.records.push(service);
            if let Some((n, e)) = self.fail
                && n == self.records.len()
            {
                return Err(e);
            }
            Ok(Guard::new(&self.live))
        }
        fn handoff(&mut self, port: u16) -> Result<Guard, Error> {
            assert_eq!(port, 4002);
            if self.no_file {
                return Err(Error::Beacon);
            }
            Ok(Guard::new(&self.handoffs))
        }
    }
    fn settings(mode: Discovery) -> Settings {
        let mut s = Settings {
            discovery: mode,
            ..Default::default()
        };
        s.identity.device = Device::Fixed(DeviceId([0, 1, 2, 3, 4, 5]));
        s.admission.password(None).unwrap();
        s
    }
    fn binder() -> impl FnMut(Role, u16) -> Result<(u16, ()), Error> {
        let mut n = 4000;
        move |_, p| {
            assert_eq!(p, 0);
            n += 1;
            Ok((n, ()))
        }
    }
    #[test]
    fn publish_effective_records_only_after_bind() {
        let mut fake = Fake::default();
        for mode in [Discovery::Off, Discovery::DnsSd] {
            let resolved = settings(mode)
                .resolve(Some("host"), None, || panic!())
                .unwrap();
            let active = resolved.start(binder(), &mut fake, 1 << 9).unwrap();
            assert_eq!(active.bindings().control.port(), 4002);
            assert_eq!(active.identity().name(), "UxPlay@host");
            if mode == Discovery::Off {
                assert!(fake.records.is_empty());
                continue;
            }
            assert_eq!(fake.live.get(), 2);
            let [raop, air] = fake.records.as_slice() else {
                panic!()
            };
            assert_eq!(raop.kind, "_raop._tcp");
            assert_eq!(air.kind, "_airplay._tcp");
            assert_eq!(raop.instance, "000102030405@UxPlay@host");
            assert_eq!(air.instance, "UxPlay@host");
            assert_eq!(raop.port, 4002);
            assert_eq!(air.port, 4002);
            assert_eq!(raop.txt["ft"], "0x200,0x0");
            assert_eq!(raop.txt["ft"], air.txt["features"]);
            assert_eq!(raop.txt["sf"], air.txt["flags"]);
            assert_eq!(raop.txt["pw"], "true");
            assert_eq!(air.txt["deviceid"], active.identity().device_id().colon());
            assert!(active.require_provider(false).is_err());
            assert_eq!(fake.live.get(), 0);
        }
    }
    #[test]
    fn two_named_loopback_receivers_survive_partial_bind_and_stop_independently() {
        use std::net::{Ipv4Addr, TcpListener, TcpStream, UdpSocket};
        use std::time::Duration;
        enum Lease {
            Tcp(TcpListener),
            Udp(UdpSocket),
        }
        let bind = |role: Role, port: u16| {
            let addr = (Ipv4Addr::LOCALHOST, port);
            let lease = if role.is_tcp() {
                Lease::Tcp(TcpListener::bind(addr).map_err(|_| Error::Bind)?)
            } else {
                Lease::Udp(UdpSocket::bind(addr).map_err(|_| Error::Bind)?)
            };
            let local = match &lease {
                Lease::Tcp(t) => t.local_addr(),
                Lease::Udp(u) => u.local_addr(),
            }
            .unwrap();
            Ok((local.port(), lease))
        };
        let mut registrar = Fake::default();
        let mut start = |name: &str, octet, ports| {
            let mut policy = Settings {
                discovery: Discovery::DnsSd,
                ports,
                ..Default::default()
            };
            policy.identity.name = name.into();
            policy.identity.device = Device::Fixed(DeviceId([2, 0, 0, 0, 0, octet]));
            policy
                .resolve(Some("host"), None, || panic!())
                .unwrap()
                .start(bind, &mut registrar, 0)
        };
        let a = start("first", 1, Ports::default()).unwrap();
        let b = start("second", 2, Ports::default()).unwrap();
        let mut third = Ports::default();
        third
            .set(
                Transport::Udp,
                &[
                    a.bindings().timing.port(),
                    a.bindings().audio_control.port(),
                    a.bindings().audio_data.port(),
                ],
            )
            .unwrap();
        assert!(matches!(start("third", 3, third), Err(Error::Bind)));
        assert_eq!(registrar.live.get(), 4);
        assert_ne!(a.identity().name(), b.identity().name());
        assert!(a.identity().device_id() != b.identity().device_id());
        let reachable = |lease: &Lease| {
            let Lease::Tcp(t) = lease else { panic!() };
            let client =
                TcpStream::connect_timeout(&t.local_addr().unwrap(), Duration::from_secs(2))
                    .unwrap();
            assert_eq!(t.accept().unwrap().1, client.local_addr().unwrap());
        };
        reachable(&a.bindings().control.lease);
        drop(a);
        assert_eq!(registrar.live.get(), 2);
        reachable(&b.bindings().control.lease);
        drop(b);
        assert_eq!(registrar.live.get(), 0);
    }

    #[test]
    fn beacon_fallback_does_not_mask_collisions_or_partial_registration() {
        for mode in [Discovery::DnsSd, Discovery::WithBeacon] {
            for fail in [
                None,
                Some((1, Error::Discovery)),
                Some((2, Error::Discovery)),
                Some((2, Error::Collision)),
            ] {
                let mut fake = Fake {
                    fail,
                    ..Default::default()
                };
                let result = settings(mode)
                    .resolve(Some("host"), None, || panic!())
                    .unwrap()
                    .start(binder(), &mut fake, 0);
                if fail.is_none()
                    || (mode == Discovery::WithBeacon
                        && !matches!(fail, Some((_, Error::Collision))))
                {
                    let active = result.unwrap();
                    assert_eq!(active.dns_sd_available(), fail.is_none());
                    assert_eq!(fake.live.get(), if fail.is_none() { 2 } else { 0 });
                    assert_eq!(
                        fake.handoffs.get(),
                        usize::from(mode == Discovery::WithBeacon)
                    );
                    drop(active);
                } else {
                    assert!(result.is_err());
                }
                assert_eq!((fake.live.get(), fake.handoffs.get()), (0, 0));
            }
        }
        let mut fake = Fake {
            no_file: true,
            ..Default::default()
        };
        assert!(
            settings(Discovery::WithBeacon)
                .resolve(Some("host"), None, || panic!())
                .unwrap()
                .start(binder(), &mut fake, 0)
                .is_err()
        );
        assert_eq!((fake.live.get(), fake.handoffs.get()), (0, 0));
    }
    #[cfg(unix)]
    #[test]
    fn handoff_rejects_parent_alias_and_tracks_directory_renames() {
        use openplayd::access::Beacon;
        use std::{
            fs,
            os::unix::fs::{DirBuilderExt, symlink},
        };
        let base = std::env::temp_dir().join(format!("m11-pinned-{}", std::process::id()));
        let make = |path: &std::path::Path| fs::DirBuilder::new().mode(0o700).create(path).unwrap();
        make(&base);
        let dir = base.join("dir");
        let moved = base.join("moved");
        let alias = base.join("link");
        make(&dir);
        symlink(&dir, &alias).unwrap();
        assert!(Beacon::create(&alias.join("file"), 3000, 7, b"test").is_err());
        let guard = Beacon::create(&dir.join("file"), 3000, 7, b"test").unwrap();
        fs::rename(&dir, &moved).unwrap();
        make(&dir);
        fs::write(dir.join("file"), b"new").unwrap();
        drop(guard);
        fs::remove_dir(moved).unwrap();
        assert_eq!(fs::read(dir.join("file")).unwrap(), b"new");
        fs::remove_file(dir.join("file")).unwrap();
        fs::remove_file(alias).unwrap();
        fs::remove_dir(dir).unwrap();
        fs::remove_dir(base).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn handoff_layout_no_clobber_and_owned_cleanup() {
        use openplayd::access::Beacon;
        use std::fs;
        let dir = std::env::temp_dir().join(format!("m11-handoff-{}", std::process::id()));
        use std::os::unix::fs::DirBuilderExt;
        fs::DirBuilder::new().mode(0o700).create(&dir).unwrap();
        let path = dir.join("handoff");
        let create = || Beacon::create(&path, 4002, 37, b"test");
        let guard = create().unwrap();
        let bytes = fs::read(&path).unwrap();
        assert_eq!(bytes[..2], 4002u16.to_ne_bytes());
        assert_eq!(bytes[2..6], 37u32.to_ne_bytes());
        assert_eq!(&bytes[6..], b"test");
        assert!(create().is_err());
        drop(guard);
        assert!(!path.exists());
        let guard = create().unwrap();
        fs::remove_file(&path).unwrap();
        fs::write(&path, b"replacement").unwrap();
        drop(guard);
        assert_eq!(fs::read(&path).unwrap(), b"replacement");
        fs::remove_file(&path).unwrap();
        std::os::unix::fs::symlink(dir.join("missing"), &path).unwrap();
        assert!(create().is_err());
        fs::remove_file(&path).unwrap();
        fs::remove_dir(dir).unwrap();
    }
}
mod cli {
    use std::{fs, process::Command};
    fn command(home: &std::path::Path) -> Command {
        let mut c = Command::new(env!("CARGO_BIN_EXE_openplayd"));
        c.arg("--receiver")
            .env_remove("UXPLAYRC")
            .env("XDG_CONFIG_HOMEDIR", home)
            .env("HOME", home);
        c
    }
    #[test]
    fn information_debug_and_errors_are_bounded_and_private() {
        let home = std::env::temp_dir().join(format!("m11-cli-{}", std::process::id()));
        fs::create_dir(&home).unwrap();
        let file = home.join(".uxplayrc");
        fs::write(&file, "pw x\n").unwrap();
        for flag in ["-v", "-h"] {
            let output = command(&home).arg(flag).output().unwrap();
            assert!(output.status.success() && output.stderr.is_empty());
            assert!(output.stdout.starts_with(b"openplayd "));
        }
        fs::write(&file, "n 'secret marker'\nnh\nallow secret-marker\n").unwrap();
        for (args, expected) in [
            (&["-d", "-d"][..], ""),
            (&["-d", "1"], "openplayd: receiver debug enabled\n"),
        ] {
            let out = command(&home).arg("--check").args(args).output().unwrap();
            assert!(out.status.success() && out.stdout.is_empty());
            assert_eq!(out.stderr, expected.as_bytes());
        }
        for args in [
            &["-d", "-pw", "xyz"][..],
            &["-rc", "secret-marker"],
            &["-pin", "10000"],
            &["-block", "--persistent"],
            &["--", "--persistent"],
            &["-n", "--export-owned-clear", "secret-marker"],
            &["-pw", "secret-marker", "--mirror"],
        ] {
            let out = command(&home).arg("--check").args(args).output().unwrap();
            assert!(!out.status.success() && out.stdout.is_empty());
            let text = String::from_utf8(out.stderr).unwrap();
            assert!(!text.is_empty() && text.len() < 100);
            for leak in ["xyz", "secret", "marker", "10000", "RTSP", "127.0.0.1"] {
                assert!(!text.contains(leak));
            }
            if args[0] == "-d" {
                assert!(text.contains("password"));
            }
        }
        fs::remove_file(&file).unwrap();
        fs::remove_dir(home).unwrap();
    }

    #[test]
    fn options_only_uses_the_control_slot_and_never_ignores_access_rules() {
        use std::{
            io::{BufRead, BufReader, Read, Write},
            net::{Shutdown, TcpListener, TcpStream},
            process::{Child, Stdio},
            sync::mpsc,
            thread,
            time::Duration,
        };
        struct Probe(Child);
        impl Drop for Probe {
            fn drop(&mut self) {
                let _ = self.0.kill();
                let _ = self.0.wait();
            }
        }
        let home = std::env::temp_dir().join(format!("m11-probe-{}", std::process::id()));
        fs::create_dir(&home).unwrap();
        let occupied = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = occupied.local_addr().unwrap();
        let port = addr.port();
        let plan = format!(
            "{},{port},{}",
            if port == 1024 { 1026 } else { 1024 },
            if port == 1025 { 1027 } else { 1025 }
        );
        let start = |extra: &[&str]| {
            let mut child = Probe(
                command(&home)
                    .args(["-nh", "-n", "test-marker", "-p", "tcp", &plan])
                    .args(extra)
                    .stdout(Stdio::null())
                    .stderr(Stdio::piped())
                    .spawn()
                    .unwrap(),
            );
            let stderr = child.0.stderr.take().unwrap();
            let (send, receive) = mpsc::channel();
            thread::spawn(move || {
                let mut line = String::new();
                BufReader::new(stderr).read_line(&mut line).unwrap();
                let _ = send.send(line);
            });
            let line = receive.recv_timeout(Duration::from_secs(10)).unwrap();
            (child, line)
        };
        let (mut denied, line) = start(&[]);
        assert_eq!(line, "openplayd: port in use\n");
        assert!(!denied.0.wait().unwrap().success());
        drop(occupied);
        for args in [
            &["-pw"][..],
            &["-pin"],
            &["-restrict"],
            &["-block", "a"],
            &["-ble"],
        ] {
            let (mut denied, line) = start(args);
            assert_eq!(
                line,
                "openplayd: receiver policy requires an unavailable provider\n"
            );
            assert!(!denied.0.wait().unwrap().success());
        }
        let (probe, line) = start(&[]);
        assert_eq!(line, "openplayd: receiver listening on loopback\n");
        let mut stream = TcpStream::connect_timeout(&addr, Duration::from_secs(5)).unwrap();
        stream
            .set_read_timeout(Some(Duration::from_secs(5)))
            .unwrap();
        stream
            .write_all(b"OPTIONS * RTSP/1.0\r\nCSeq: 1\r\n\r\n")
            .unwrap();
        stream.shutdown(Shutdown::Write).unwrap();
        let mut response = String::new();
        stream.read_to_string(&mut response).unwrap();
        assert!(response.starts_with("RTSP/1.0 200 OK"));
        drop(probe);
        fs::remove_dir(home).unwrap();
    }

    #[test]
    fn malformed_sensitive_switches_cannot_cross_mode_boundaries() {
        for args in [
            &["--persistent"][..],
            &["--mirror", "--persistent", "--persistent"],
            &["--native", "--bind", "--persistent"],
            &["--direct", "--", "--persistent"],
            &[
                "--mirror",
                "--bind",
                "127.0.0.1:0",
                "--sound",
                "--persistent",
            ],
            &[
                "--mirror",
                "--bind",
                "127.0.0.1:0",
                "--sound",
                "--export-owned-clear",
                "secret-marker",
            ],
            &[
                "--native",
                "--bind",
                "127.0.0.1:0",
                "--export-owned-clear",
                "secret-marker",
            ],
            &["--list-pairings", "bad"],
            &["--forget-pairing"],
            &["--forget-all-pairings", "bad"],
        ] {
            let result = Command::new(env!("CARGO_BIN_EXE_openplayd"))
                .args(args)
                .output()
                .unwrap();
            assert!(!result.status.success() && result.stdout.is_empty());
            let text = String::from_utf8(result.stderr).unwrap();
            assert!(
                !text.contains("secret-marker")
                    && !text.contains("127.0.0.1")
                    && !text.contains("RTSP on")
            );
        }
    }
    #[cfg(unix)]
    #[test]
    fn simulated_beacon_is_opt_in_and_leaves_no_file() {
        let home = std::env::temp_dir().join(format!("m11-simulation-{}", std::process::id()));
        use std::os::unix::fs::DirBuilderExt;
        fs::DirBuilder::new().mode(0o700).create(&home).unwrap();
        let beacon = home.join(".uxplay.ble");
        let run = || {
            command(&home)
                .args(["--simulate-discovery", "-nh", "-ble"])
                .output()
                .unwrap()
        };
        let out = run();
        assert!(out.status.success() && out.stdout.is_empty());
        assert!(!beacon.exists());
        fs::write(&beacon, b"unrelated").unwrap();
        assert!(!run().status.success());
        assert_eq!(fs::read(&beacon).unwrap(), b"unrelated");
        fs::remove_file(beacon).unwrap();
        fs::remove_dir(home).unwrap();
    }
}
