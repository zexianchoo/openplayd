//! A loopback web server for tests, here and in `tests/direct.rs`.
#![allow(dead_code, reason = "each user needs only a part")]
use std::{
    io::{BufRead, BufReader, Write},
    net::{SocketAddr, TcpListener, TcpStream},
    sync::{Arc, Mutex},
    thread,
    time::Duration,
};

pub struct Reply {
    head: String,
    body: Vec<u8>,
    hang: bool,
    slow: Option<Slow>,
}

/// After `quick` bytes, sends `count` more each `pause`.
struct Slow {
    quick: usize,
    count: usize,
    pause: Duration,
}

impl Reply {
    fn new(status: &str, fields: &str, body: &[u8]) -> Self {
        Self {
            head: format!(
                "HTTP/1.1 {status}\r\nConnection: close\r\n{fields}Content-Length: {}\r\n\r\n",
                body.len()
            ),
            body: body.to_vec(),
            hang: false,
            slow: None,
        }
    }

    pub fn ok(body: &[u8]) -> Self {
        Self::new("200 OK", "", body)
    }

    pub fn status(status: u16) -> Self {
        Self::new(&format!("{status} Status"), "", b"")
    }

    pub fn redirect(place: &str) -> Self {
        Self::new("302 Found", &format!("Location: {place}\r\n"), b"")
    }

    /// Announces all of `body` but sends only the start.
    pub fn cut(body: &[u8], sent: usize) -> Self {
        let mut reply = Self::ok(body);
        reply.body.truncate(sent);
        reply
    }

    /// Breaks the connection after this many bytes.
    pub fn truncate(&mut self, sent: usize) {
        self.body.truncate(sent);
    }

    /// After this many bytes, sends one more each 500 ms. Found by QA: no single
    /// read takes long, so only the rate gives this away.
    pub fn trickle(mut self, after: usize) -> Self {
        self.slow = Some(Slow {
            quick: after,
            count: 1,
            pause: Duration::from_millis(500),
        });
        self
    }

    /// Sends this many bytes a second.
    pub fn throttle(mut self, rate: usize) -> Self {
        self.slow = Some(Slow {
            quick: 0,
            count: (rate / 10).max(1),
            pause: Duration::from_millis(100),
        });
        self
    }

    pub fn hang() -> Self {
        Self {
            hang: true,
            ..Self::ok(b"")
        }
    }

    pub fn ranged(body: &[u8], range: Option<(usize, Option<usize>)>) -> Self {
        let Some((first, last)) = range else {
            return Self::ok(body);
        };
        let last = last.unwrap_or(usize::MAX).min(body.len() - 1);
        let field = format!("Content-Range: bytes {first}-{last}/{}\r\n", body.len());
        Self::new("206 Partial Content", &field, &body[first..=last])
    }
}

pub type Range = Option<(usize, Option<usize>)>;

pub struct Origin {
    pub address: SocketAddr,
    hits: Arc<Mutex<Vec<String>>>,
}

impl Origin {
    pub fn new(answer: impl Fn(&str, Range) -> Reply + Send + Sync + 'static) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        let hits: Arc<Mutex<Vec<String>>> = Arc::default();
        let (seen, answer) = (hits.clone(), Arc::new(answer));
        thread::spawn(move || {
            for stream in listener.incoming().flatten() {
                let (seen, answer) = (seen.clone(), answer.clone());
                thread::spawn(move || serve(stream, &seen, &*answer));
            }
        });
        Self { address, hits }
    }

    pub fn url(&self, path: &str) -> String {
        format!("http://{}{path}", self.address)
    }

    pub fn hits(&self) -> Vec<String> {
        self.hits.lock().unwrap().clone()
    }
}

fn serve(
    mut stream: TcpStream,
    seen: &Mutex<Vec<String>>,
    answer: &dyn Fn(&str, Range) -> Reply,
) -> Option<()> {
    let mut lines = BufReader::new(stream.try_clone().ok()?).lines();
    let first = lines.next()?.ok()?;
    let path = first.split(' ').nth(1)?.to_owned();
    let mut range = None;
    for line in lines.map_while(Result::ok).take_while(|l| !l.is_empty()) {
        if let Some(value) = line.to_ascii_lowercase().strip_prefix("range: bytes=") {
            let (first, last) = value.split_once('-')?;
            range = Some((first.parse().ok()?, last.parse().ok()));
        }
    }
    seen.lock().unwrap().push(path.clone());
    let reply = answer(&path, range);
    if reply.hang {
        thread::sleep(Duration::from_secs(30));
    }
    stream.write_all(reply.head.as_bytes()).ok()?;
    let Some(slow) = reply.slow else {
        return stream.write_all(&reply.body).ok();
    };
    let (quick, rest) = reply.body.split_at(slow.quick.min(reply.body.len()));
    stream.write_all(quick).ok()?;
    for bytes in rest.chunks(slow.count) {
        thread::sleep(slow.pause);
        stream.write_all(bytes).ok()?;
    }
    Some(())
}
