use openplayd::receiver::{Capabilities, Error, Receiver, SessionOutcome};
use std::{
    io::{Read, Write},
    net::{Ipv4Addr, SocketAddr, TcpListener, TcpStream},
    time::{Duration, Instant},
};

const LIMIT: Duration = Duration::from_secs(2);

fn probe(addr: SocketAddr) -> TcpStream {
    let mut client = TcpStream::connect_timeout(&addr, LIMIT).unwrap();
    client.set_read_timeout(Some(LIMIT)).unwrap();
    client.set_write_timeout(Some(LIMIT)).unwrap();
    client
        .write_all(b"OPTIONS * RTSP/1.0\r\nCSeq: 42\r\n\r\n")
        .unwrap();
    let expected = b"RTSP/1.0 200 OK\r\nCSeq: 42\r\nPublic: OPTIONS\r\nContent-Length: 0\r\n\r\n";
    let mut reply = vec![0; expected.len()];
    client.read_exact(&mut reply).unwrap();
    assert_eq!(&reply, expected);
    client
}

#[test]
fn construct_without_binding_then_start_and_isolate_failures() {
    let local: SocketAddr = (Ipv4Addr::LOCALHOST, 0).into();
    assert!(matches!(
        Receiver::loopback((Ipv4Addr::UNSPECIFIED, 0).into()),
        Err(Error::InvalidConfig)
    ));
    let reserved = TcpListener::bind(local).unwrap();
    let addr = reserved.local_addr().unwrap();
    let first = Receiver::loopback(addr).unwrap();
    let second = Receiver::loopback(local).unwrap();
    drop(reserved);
    let mut one = first.start().unwrap();
    assert_eq!(one.local_addr(), addr);
    assert_eq!(one.capabilities(), Capabilities::OptionsOnly);
    assert!(matches!(
        Receiver::loopback(addr).unwrap().start(),
        Err(Error::PortInUse)
    ));
    let mut client = probe(addr);
    let mut two = second.start().unwrap();
    assert_ne!(two.local_addr(), addr);
    drop(probe(two.local_addr()));
    assert_eq!(
        two.outcomes().recv_timeout(LIMIT).unwrap(),
        SessionOutcome::Closed
    );

    client.write_all(b"OPT").unwrap();
    let start = Instant::now();
    one.shutdown().unwrap();
    assert!(start.elapsed() < LIMIT);
    assert_eq!(
        one.outcomes().try_recv().unwrap(),
        SessionOutcome::Cancelled
    );
    // An intentional abort with unread request bytes can produce an RST
    // instead of EOF. Neither data nor a timeout is a successful stop.
    match client.read(&mut [0]) {
        Ok(0) => (),
        Err(err) if err.kind() == std::io::ErrorKind::ConnectionReset => (),
        other => panic!("cancelled client still open or unexpected I/O: {other:?}"),
    }
    let restarted = Receiver::loopback(addr).unwrap().start().unwrap();
    one.shutdown().unwrap();
    drop(probe(addr));
    drop(restarted);
    let _bound = TcpListener::bind(addr).unwrap();
    drop(probe(two.local_addr()));
    two.shutdown().unwrap();
}
