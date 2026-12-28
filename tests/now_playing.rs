//! External Rust consumer of the music hook. Only the synthetic bodies cross
//! loopback here. This is not pairing, RTSP negotiation or a device test.
#![cfg(feature = "artwork")]

use openplayd::{
    auth::{Decision, Provider},
    output::now_playing::{Cover, Metadata, NowPlaying, Sink},
    session::{Command, ConnectionId, Phase, Registry, Shutdown, State},
};
use std::{
    cell::RefCell,
    io::{self, Read, Write},
    net::{TcpListener, TcpStream},
    rc::Rc,
    sync::mpsc::{self, Sender},
    task::Poll,
    time::{Duration, Instant},
};

const TIMEOUT: Duration = Duration::from_secs(5);
const LIFETIME: Duration = Duration::from_secs(60);
struct Policy;
impl Provider for Policy {
    fn poll(&mut self, _: Duration) -> Poll<Decision> {
        Poll::Ready(Decision::Granted {
            expires_at: LIFETIME,
        })
    }
}
struct Output(Rc<RefCell<Option<NowPlaying>>>);
impl Shutdown for Output {
    fn run(&mut self, phase: Phase) -> io::Result<()> {
        if phase == Phase::StopOutput {
            self.0.borrow_mut().take();
        }
        Ok(())
    }
}

struct Screen {
    encoded: Vec<u8>,
    events: Sender<&'static str>,
}
impl Sink for Screen {
    fn present(&mut self, metadata: &Metadata, cover: Option<&Cover>) {
        assert_eq!(metadata.title.as_deref(), Some("track"));
        assert_eq!(metadata.album.as_deref(), Some("album"));
        assert_eq!(metadata.artist.as_deref(), Some("artist"));
        if let Some(cover) = cover {
            assert_eq!(cover.content_type, "image/png");
            assert_eq!(cover.encoded, self.encoded);
            assert_eq!(cover.rgba, [1, 2, 3, 255, 4, 5, 6, 99]);
            self.events.send("art").unwrap();
        } else {
            self.events.send("text").unwrap();
        }
    }
    fn clear(&mut self) {
        self.events.send("clear").unwrap();
    }
}

#[test]
fn library_consumer_clears_display_on_registry_expiry() -> io::Result<()> {
    let listener = TcpListener::bind("127.0.0.1:0")?;
    let mut sender = TcpStream::connect_timeout(&listener.local_addr()?, TIMEOUT)?;
    let (mut receiver, _) = listener.accept()?;
    sender.set_write_timeout(Some(TIMEOUT))?;
    receiver.set_read_timeout(Some(TIMEOUT))?;
    let origin = Instant::now();
    let output = Rc::new(RefCell::new(None));
    let mut registry = Registry::new(1, TIMEOUT);
    let id = registry
        .connect(ConnectionId(1), Policy, Output(output.clone()))
        .unwrap();
    registry.step(&id, Command::Authorize).unwrap();
    registry.advance_to(Duration::ZERO).unwrap();
    assert_eq!(registry.state(&id), Some(State::Ready));
    let text = b"mlit\0\0\0(minm\0\0\0\x05trackasar\0\0\0\x06artistasal\0\0\0\x05album";
    let mut art = Vec::new();
    {
        let mut encoder = png::Encoder::new(&mut art, 2, 1);
        encoder.set_color(png::ColorType::Rgba);
        let mut writer = encoder.write_header().unwrap();
        writer
            .write_image_data(&[1, 2, 3, 255, 4, 5, 6, 99])
            .unwrap();
    }
    let (events, rx) = mpsc::channel();
    *output.borrow_mut() = Some(NowPlaying::new(
        &id,
        origin + LIFETIME,
        Screen {
            encoded: art.clone(),
            events,
        },
    )?);
    for (order, mime, body, expected) in [
        (1, "application/x-dmap-tagged", text.as_slice(), "text"),
        (2, "image/png", art.as_slice(), "art"),
    ] {
        sender.write_all(body)?;
        let mut received = vec![0; body.len()];
        receiver.read_exact(&mut received)?;
        assert!(output.borrow_mut().as_mut().unwrap().parameter(
            &id,
            mime,
            Some("rtptime=123"),
            order,
            &received
        ));
        assert_eq!(rx.recv_timeout(TIMEOUT).unwrap(), expected);
    }
    registry.advance_to(LIFETIME).unwrap();
    assert!(output.borrow().is_none());
    assert_eq!(rx.recv_timeout(TIMEOUT).unwrap(), "clear");
    assert!(rx.try_recv().is_err());
    Ok(())
}
