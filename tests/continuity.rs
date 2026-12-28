//! Not a test by itself: `scripts/check_continuity.py --player receiver` runs this.
//! It joins the real receiver to the provider crate's sender over loopback TCP, with
//! PIN pairing, encryption and the public control requests. The two outputs report what
//! they are given instead of showing it. This is a simulated sender, not an Apple one.
//!
//! Arguments: the one allowed origin, `127.0.0.1:PORT`. Commands are lines on stdin:
//! `play URL START`, `seek SECONDS`, `rate 0|1`, `info`, `stop`. Records on stdout are a
//! kind byte, wall time (f64), length (u32), both little-endian, and the payload:
//! `v` 16 marker blocks of one picture, `a` mono s16 sound at 44.1 kHz, `r` one reply
//! (the property list for `info`), `n` one notice, `o` an output that opened
//! and `d` one that closed.
use cidermill_airplay::{
    OsRng,
    client::{ControlChannel, PinKind},
};
use openplayd::{
    direct::{Notice, Outputs, Picture, Policy},
    mirror::{OpenOutput, Output},
    native::Receiver,
};
use std::{
    error::Error,
    io::{self, BufRead, Write},
    net::{SocketAddr, TcpListener, TcpStream},
    sync::{Arc, Mutex, mpsc},
    thread,
    time::{Duration, SystemTime, UNIX_EPOCH},
};

const PICTURE: Picture = Picture {
    width: 320,
    height: 180,
    rate: 25,
};
const BLOCKS: usize = 16;
const WAIT: Duration = Duration::from_secs(20);

#[derive(Clone)]
struct Records(Arc<Mutex<io::Stdout>>);

impl Records {
    fn write(&self, kind: u8, payload: &[u8]) -> io::Result<()> {
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_err(io::Error::other)?
            .as_secs_f64();
        let mut record = vec![kind];
        record.extend(now.to_le_bytes());
        record.extend((payload.len() as u32).to_le_bytes());
        record.extend(payload);
        let mut out = self.0.lock().map_err(|_| io::ErrorKind::Other)?;
        out.write_all(&record)?;
        out.flush()
    }
}

struct Sink(u8, Records);

impl Write for Sink {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        let payload: Vec<u8> = if self.0 == b'v' {
            let (width, height) = (PICTURE.width as usize, PICTURE.height as usize);
            if bytes.len() != width * height * 3 / 2 {
                return Err(io::ErrorKind::InvalidData.into());
            }
            // The middle of each block, in the bottom quarter of the brightness plane.
            let row = height * 7 / 8 * width;
            (0..BLOCKS)
                .map(|block| bytes[row + (2 * block + 1) * width / (2 * BLOCKS)])
                .collect()
        } else {
            bytes
                .as_chunks::<4>()
                .0
                .iter()
                .flat_map(|frame| [frame[0], frame[1]])
                .collect()
        };
        self.1.write(self.0, &payload)?;
        Ok(bytes.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

impl Drop for Sink {
    fn drop(&mut self) {
        let _ = self.1.write(b'd', &[self.0]);
    }
}

fn sink(kind: u8, records: &Records) -> OpenOutput {
    let records = records.clone();
    Box::new(move || {
        records.write(b'o', &[kind])?;
        Ok(Box::new(Sink(kind, records.clone())) as Output)
    })
}

fn command(channel: &mut ControlChannel, line: &str) -> Result<Vec<u8>, Box<dyn Error>> {
    let mut words = line.split_whitespace();
    let mut word = || words.next().ok_or("incomplete command");
    match word()? {
        "play" => {
            let url = word()?.to_owned();
            channel.play_url(&url, word()?.parse()?)?;
            channel.start_playback()?;
        }
        "seek" => channel.scrub(word()?.parse()?)?,
        "rate" => channel.set_rate(word()?.parse()?)?,
        "stop" => channel.stop_playback()?,
        "info" => {
            let request = channel.connection().playback_info_request();
            return Ok(channel.request(request)?.body);
        }
        _ => return Err("unknown command".into()),
    }
    Ok(b"ok".to_vec())
}

fn main() -> Result<(), Box<dyn Error>> {
    // `cargo test` runs this too, perhaps with options meant for real tests.
    let origin = std::env::args().nth(1).and_then(|word| word.parse().ok());
    let Some(origin): Option<SocketAddr> = origin else {
        println!("Run by scripts/check_continuity.py --player receiver. Nothing was tested.");
        return Ok(());
    };
    let records = Records(Arc::new(Mutex::new(io::stdout())));
    let (show, pins) = mpsc::channel();
    let notices = records.clone();
    let receiver = Receiver::new(move |pin| {
        let _ = show.send(pin.to_owned());
    })
    .with_direct(Outputs {
        decoder: "ffmpeg".into(),
        picture: PICTURE,
        video: sink(b'v', &records),
        sound: Some(sink(b'a', &records)),
        policy: Policy::public().allowing([origin]),
        notice: Box::new(move |notice: Notice| {
            let _ = notices.write(b'n', format!("{notice:?}").as_bytes());
        }),
    });
    let receiver = Arc::new(receiver);
    let listener = TcpListener::bind("127.0.0.1:0")?;
    let address = listener.local_addr()?;
    // Never advertised, and only this process can know the port in time to use it.
    thread::spawn(move || {
        for stream in listener.incoming().map_while(Result::ok) {
            let receiver = receiver.clone();
            thread::spawn(move || {
                let _ = receiver.serve(stream);
            });
        }
    });

    let builder = ControlChannel::builder("127.0.0.1").port(address.port());
    let mut channel: ControlChannel<TcpStream> = builder.timeout(WAIT).connect()?;
    channel.show_pin(PinKind::Hap)?;
    let credentials = channel.pair_hap(&pins.recv_timeout(WAIT)?, &mut OsRng)?;
    let keys = channel.verify_stored(&credentials, &mut OsRng)?;
    channel.enable_encryption(&keys)?;
    records.write(b'r', b"ready")?;
    for line in io::stdin().lock().lines() {
        let reply = command(&mut channel, &line?)
            .unwrap_or_else(|error| format!("error {error}").into_bytes());
        records.write(b'r', &reply)?;
    }
    Ok(())
}
