//! Videos by URL through the real control path, relay and FFmpeg, into outputs in
//! memory. The sender is the provider crate's, so this shows self-consistency,
//! not Apple interoperability. Needs `ffmpeg` with libx264.
#[path = "../src/direct/testing.rs"]
mod testing;

use cidermill_airplay::{
    OsRng,
    cipher::EncryptedTransport,
    client::{ControlChannel, PinKind},
    pairing::HapCredentials,
    play::PlaybackInfo,
    rtsp::{Protocol, Request},
};
use openplayd::{
    direct::{Notice, Outputs, Picture, Policy, Reason},
    mirror::{OpenOutput, Output},
    native::Receiver,
};
use plist::{Dictionary, Value};
use std::{
    fs,
    io::{self, Read, Write},
    net::{Shutdown, SocketAddr, TcpListener},
    path::PathBuf,
    process::{Command, Stdio},
    sync::{
        Arc, Mutex, OnceLock,
        atomic::{AtomicBool, AtomicUsize, Ordering},
        mpsc,
    },
    thread,
    time::{Duration, Instant},
};
use testing::{Origin, Range, Reply};

const RATE: usize = 30;
const BITS: usize = 12;
const BLOCK: usize = 16;
const WIDTH: usize = BITS * BLOCK;
const HEIGHT: usize = 32;
const SECONDS: usize = 24;

/// A film whose pictures show their number in blocks, with a beep each second.
struct Film {
    folder: PathBuf,
    mp4: Vec<u8>,
}

fn film() -> &'static Film {
    static FILM: OnceLock<Film> = OnceLock::new();
    FILM.get_or_init(|| {
        let folder = std::env::temp_dir().join(format!("openplayd-direct-{}", std::process::id()));
        fs::create_dir_all(&folder).unwrap();
        let run = |args: &str, input: &[u8]| {
            let mut child = Command::new("ffmpeg")
                .args(["-nostdin", "-v", "error", "-y"])
                .args(args.split_ascii_whitespace())
                .current_dir(&folder)
                .stdin(Stdio::piped())
                .spawn()
                .expect("these tests need ffmpeg");
            child.stdin.take().unwrap().write_all(input).unwrap();
            assert!(child.wait().unwrap().success());
        };
        let rows: Vec<u8> = (0..SECONDS * RATE)
            .flat_map(|n| (0..BITS).map(move |bit| if n >> bit & 1 == 1 { 235 } else { 16 }))
            .collect();
        run(
            &format!(
                "-f rawvideo -pix_fmt gray -s {BITS}x1 -r {RATE} -i - -f lavfi -i \
                 aevalsrc=if(lt(mod(t\\,1)\\,0.1)\\,0.8*sin(6283*t)\\,0):s=44100:d={SECONDS} \
                 -vf scale={WIDTH}:{HEIGHT}:flags=neighbor,format=yuv420p -c:v libx264 -g 30 \
                 -c:a aac -movflags +faststart film.mp4"
            ),
            &rows,
        );
        run(
            "-i film.mp4 -c copy -hls_time 2 -hls_playlist_type vod film.m3u8",
            b"",
        );
        run(
            "-i film.mp4 -c copy -hls_time 6 -hls_playlist_type vod long.m3u8",
            b"",
        );
        Film {
            mp4: fs::read(folder.join("film.mp4")).unwrap(),
            folder,
        }
    })
}

fn size(name: &str) -> usize {
    fs::metadata(film().folder.join(name)).unwrap().len() as usize
}

/// Bytes a second.
const SLOW_FILE: usize = 4000;

/// The film as a file and as a playlist.
fn healthy(path: &str, range: Range) -> Reply {
    let film = film();
    match path {
        "/film.mp4" => Reply::ranged(&film.mp4, range),
        _ => match fs::read(film.folder.join(&path[1..])) {
            Ok(bytes) => Reply::ok(&bytes),
            Err(_) => Reply::status(404),
        },
    }
}

/// Everything the outputs got.
#[derive(Default)]
struct Room {
    shown: Mutex<Vec<(Instant, usize)>>,
    beeps: Mutex<Vec<Instant>>,
    samples: AtomicUsize,
    open: AtomicUsize,
    blocked: AtomicBool,
    notices: Mutex<Vec<Notice>>,
}

struct Screen(Arc<Room>);
struct Speaker {
    room: Arc<Room>,
    quiet: usize,
}

impl Write for Screen {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        assert_eq!(bytes.len(), WIDTH * HEIGHT * 3 / 2);
        if self.0.blocked.load(Ordering::SeqCst) {
            return Err(io::ErrorKind::WouldBlock.into());
        }
        let bit = |bit| bytes[HEIGHT / 2 * WIDTH + bit * BLOCK + BLOCK / 2] > 128;
        let number = (0..BITS).filter(|b| bit(*b)).map(|bit| 1 << bit).sum();
        self.0.shown.lock().unwrap().push((Instant::now(), number));
        Ok(bytes.len())
    }
    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

impl Write for Speaker {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        let now = Instant::now();
        assert_eq!(bytes.len() % 4, 0);
        for (index, sample) in bytes.as_chunks::<4>().0.iter().enumerate() {
            let loud = i16::from_le_bytes([sample[0], sample[1]]).unsigned_abs() > 6000;
            if loud && self.quiet > 8820 {
                let later = Duration::from_micros(index as u64 * 1_000_000 / 44_100);
                self.room.beeps.lock().unwrap().push(now + later);
            }
            self.quiet = if loud { 0 } else { self.quiet + 1 };
        }
        self.room
            .samples
            .fetch_add(bytes.len() / 4, Ordering::SeqCst);
        Ok(bytes.len())
    }
    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

impl Drop for Screen {
    fn drop(&mut self) {
        self.0.open.fetch_sub(1, Ordering::SeqCst);
    }
}
impl Drop for Speaker {
    fn drop(&mut self) {
        self.room.open.fetch_sub(1, Ordering::SeqCst);
    }
}

impl Room {
    fn count(&self) -> usize {
        self.shown.lock().unwrap().len()
    }
    /// Numbers of the pictures shown after the first `from`.
    fn since(&self, from: usize) -> Vec<usize> {
        let shown = self.shown.lock().unwrap();
        shown[from.min(shown.len())..].iter().map(|s| s.1).collect()
    }
    fn failed(&self) -> Option<Reason> {
        self.notices.lock().unwrap().iter().find_map(|n| match n {
            Notice::Failed(reason) => Some(*reason),
            _ => None,
        })
    }
    /// Waits for `count` more pictures and returns their numbers.
    #[track_caller]
    fn expect(&self, from: usize, count: usize) -> Vec<usize> {
        eventually(Duration::from_secs(6), || self.count() >= from + count);
        self.since(from)
    }
}

#[track_caller]
fn eventually(limit: Duration, done: impl Fn() -> bool) {
    let end = Instant::now() + limit;
    while !done() {
        assert!(Instant::now() < end, "not within {limit:?}");
        thread::sleep(Duration::from_millis(5));
    }
}

#[track_caller]
fn consecutive(numbers: &[usize]) {
    let steps = numbers.windows(2).all(|pair| pair[1] == pair[0] + 1);
    assert!(steps, "{numbers:?}");
}

struct Home {
    address: SocketAddr,
    pins: Mutex<mpsc::Receiver<String>>,
    room: Arc<Room>,
}

/// A receiver that may only reach `origins`.
fn home(origins: &[&Origin]) -> Home {
    let room = Arc::new(Room::default());
    let (screen, speaker) = (room.clone(), room.clone());
    house(
        origins,
        room,
        Box::new(move || {
            screen.open.fetch_add(1, Ordering::SeqCst);
            Ok(Box::new(Screen(screen.clone())) as Output)
        }),
        Box::new(move || {
            speaker.open.fetch_add(1, Ordering::SeqCst);
            let room = speaker.clone();
            Ok(Box::new(Speaker {
                room,
                quiet: 44_100,
            }) as Output)
        }),
    )
}

const PICTURE: Picture = Picture {
    width: WIDTH as u32,
    height: HEIGHT as u32,
    rate: RATE as u32,
};

fn house(origins: &[&Origin], room: Arc<Room>, video: OpenOutput, sound: OpenOutput) -> Home {
    let (show, pins) = mpsc::channel();
    let notices = room.clone();
    let receiver = Receiver::new(move |pin| show.send(pin.to_owned()).unwrap());
    let receiver = receiver.with_direct(Outputs {
        decoder: "ffmpeg".into(),
        picture: PICTURE,
        video,
        sound: Some(sound),
        policy: Policy::public().allowing(origins.iter().map(|o| o.address)),
        notice: Box::new(move |notice| notices.notices.lock().unwrap().push(notice)),
    });
    let receiver = Arc::new(receiver);
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = listener.local_addr().unwrap();
    thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            let receiver = receiver.clone();
            thread::spawn(move || receiver.serve(stream));
        }
    });
    Home {
        address,
        pins: Mutex::new(pins),
        room,
    }
}

struct Phone {
    channel: ControlChannel,
    credentials: HapCredentials,
}

impl Home {
    fn connect(&self) -> ControlChannel {
        ControlChannel::builder("127.0.0.1")
            .port(self.address.port())
            .timeout(Duration::from_secs(5))
            .connect()
            .unwrap()
    }

    /// Pairs a new sender with the PIN.
    fn phone(&self) -> Phone {
        let mut channel = self.connect();
        channel.show_pin(PinKind::Hap).unwrap();
        let pin = self.pins.lock().unwrap().recv().unwrap();
        let credentials = channel.pair_hap(&pin, &mut OsRng).unwrap();
        let keys = channel.verify_stored(&credentials, &mut OsRng).unwrap();
        channel.enable_encryption(&keys).unwrap();
        Phone {
            channel,
            credentials,
        }
    }

    /// Another connection of the same sender, without a PIN.
    fn again(&self, phone: &Phone) -> Phone {
        let mut channel = self.connect();
        let keys = channel
            .verify_stored(&phone.credentials, &mut OsRng)
            .unwrap();
        channel.enable_encryption(&keys).unwrap();
        Phone {
            channel,
            credentials: phone.credentials.clone(),
        }
    }
}

impl Phone {
    fn post(&mut self, path: &str, body: Vec<u8>) -> u16 {
        let request = Request::new("POST", path, Protocol::Http, body);
        self.channel.request(request).unwrap().status
    }

    fn play(&mut self, url: &str, start: f64) -> u16 {
        self.post(
            "/play",
            binary([
                ("Content-Location", url.into()),
                ("Start-Position-Seconds", start.into()),
            ]),
        )
    }

    fn info(&mut self) -> PlaybackInfo {
        self.channel.playback_info().unwrap()
    }

    fn raw_info(&mut self) -> Dictionary {
        let request = Request::new("GET", "/playback-info", Protocol::Http, Vec::new());
        plist::from_bytes(&self.channel.request(request).unwrap().body).unwrap()
    }
}

fn binary<const N: usize>(fields: [(&str, Value); N]) -> Vec<u8> {
    let dict: Dictionary = fields.map(|(k, v)| (k.to_owned(), v)).into_iter().collect();
    let mut body = Vec::new();
    Value::Dictionary(dict).to_writer_binary(&mut body).unwrap();
    body
}

#[test]
fn a_file_plays_in_step_to_its_end() {
    let origin = Origin::new(healthy);
    let home = home(&[&origin]);
    let mut phone = home.phone();
    // The whole modern sequence, which also opens the event port.
    let start = (SECONDS - 4) as f64;
    let _media = phone
        .channel
        .start_url_playback(&origin.url("/film.mp4"), start)
        .unwrap();
    let first = home.room.expect(0, RATE)[0];
    assert!(first.abs_diff((SECONDS - 4) * RATE) <= 1, "{first}");
    let info = phone.info();
    assert_eq!(info.rate, Some(1.0));
    assert!((info.duration_seconds.unwrap() - SECONDS as f64).abs() < 0.2);
    assert!((info.position_seconds.unwrap() - start - 1.0).abs() < 0.5);

    eventually(Duration::from_secs(6), || {
        home.room.notices.lock().unwrap().contains(&Notice::Ended)
    });
    let shown = home.room.shown.lock().unwrap().clone();
    consecutive(&shown.iter().map(|s| s.1).collect::<Vec<_>>());
    assert!(shown.last().unwrap().1 >= SECONDS * RATE - 2);
    let beeps = home.room.beeps.lock().unwrap().clone();
    assert!(beeps.len() >= 3, "{}", beeps.len());
    for beep in beeps {
        let nearest = shown.iter().filter(|s| s.1 % RATE == 0);
        let offset = nearest
            .map(|s| s.0.max(beep) - s.0.min(beep))
            .min()
            .unwrap();
        assert!(offset < Duration::from_millis(100), "{offset:?}");
    }
    let info = phone.info();
    assert_eq!(info.rate, Some(0.0));
    assert_eq!(info.position_seconds, info.duration_seconds);
    // Going back works after the end too.
    let from = home.room.count();
    phone.channel.scrub(2.0).unwrap();
    assert!(home.room.expect(from, 5)[0].abs_diff(60) <= 1);

    phone.channel.stop_playback().unwrap();
    assert_eq!(home.room.open.load(Ordering::SeqCst), 0);
    assert!(phone.info().is_idle);
}

fn seeks(path: &str) {
    let origin = Origin::new(healthy);
    let home = home(&[&origin]);
    let room = &home.room;
    let mut phone = home.phone();
    assert_eq!(phone.play(&origin.url(path), 0.0), 200);
    // In a playlist, sound starts just before the first picture, which is repeated.
    consecutive(&room.expect(0, 20)[1..]);

    // Within a segment, forward and backward, then several at once.
    for target in [13.5, 3.0, 20.2] {
        let begun = Instant::now();
        phone.channel.scrub(target).unwrap();
        let from = room.count();
        let shown = room.expect(from, 20);
        assert!(
            shown[0].abs_diff((target * RATE as f64) as usize) <= 2,
            "{target}: {shown:?}"
        );
        consecutive(&shown[1..]);
        assert!(begun.elapsed() < Duration::from_secs(3));
    }
    for target in [2.0, 18.0, 6.0, 15.0, 9.0] {
        phone.channel.scrub(target).unwrap();
    }
    let from = room.count();
    let shown = room.expect(from, 20);
    assert!(shown[0].abs_diff(270) <= 2, "only the last one: {shown:?}");
    assert_eq!(phone.info().rate, Some(1.0));

    // Out of range changes nothing.
    assert_eq!(phone.post("/scrub?position=99", vec![]), 400);
    assert_eq!(phone.post("/scrub?position=-1", vec![]), 400);
    assert_eq!(phone.post("/scrub?position=nan", vec![]), 400);
    assert_eq!(phone.post("/rate?value=2", vec![]), 501);
    let from = room.count();
    consecutive(&room.expect(from, 10));

    // A paused seek shows its picture and stays there.
    phone.channel.set_rate(0.0).unwrap();
    let (from, samples) = (room.count(), room.samples.load(Ordering::SeqCst));
    phone.channel.scrub(5.0).unwrap();
    room.expect(from, 1);
    thread::sleep(Duration::from_millis(500));
    let shown = room.since(from);
    assert!(shown.len() == 1 && shown[0].abs_diff(150) <= 2, "{shown:?}");
    assert_eq!(room.samples.load(Ordering::SeqCst), samples);
    let info = phone.info();
    assert_eq!(info.rate, Some(0.0));
    assert!((info.position_seconds.unwrap() - 5.0).abs() < 0.1);
    phone.channel.set_rate(1.0).unwrap();
    let shown = room.expect(from, 20);
    assert!(shown[0] <= shown[1] && shown[1] <= shown[0] + 1);
    consecutive(&shown[1..]);
}

#[test]
fn seeks_in_a_file_land_on_the_last_target() {
    seeks("/film.mp4");
}

#[test]
fn seeks_in_a_playlist_land_on_the_last_target() {
    seeks("/film.m3u8");
}

#[test]
fn a_brief_outage_is_survived_and_a_lasting_one_ends_playback() {
    let missing = Arc::new(AtomicUsize::new(0));
    let count = missing.clone();
    let origin = Origin::new(move |path, range| match path {
        "/film2.ts" if count.fetch_add(1, Ordering::SeqCst) < 4 => Reply::status(404),
        "/film6.ts" => Reply::hang(),
        _ => healthy(path, range),
    });
    let home = home(&[&origin]);
    let mut phone = home.phone();
    assert_eq!(phone.play(&origin.url("/film.m3u8"), 3.0), 200);
    // Past the segment that was missing at first, without losing a picture.
    eventually(Duration::from_secs(10), || home.room.count() >= 100);
    let shown = home.room.since(1);
    assert!(missing.load(Ordering::SeqCst) >= 5);
    consecutive(&shown);

    // Segment 6 never comes: 12 to 14 s.
    phone.channel.scrub(11.0).unwrap();
    let begun = Instant::now();
    eventually(Duration::from_secs(17), || home.room.failed().is_some());
    let last = home.room.shown.lock().unwrap().last().unwrap().0;
    assert!(
        last.elapsed() < Duration::from_secs(15),
        "{:?}",
        last.elapsed()
    );
    assert!(begun.elapsed() > Duration::from_secs(8));
    assert_eq!(
        home.room.open.load(Ordering::SeqCst),
        0,
        "no frozen picture"
    );
    let info = phone.raw_info();
    assert_eq!(info["readyToPlay"].as_boolean(), Some(false));
    assert!(info.contains_key("error") && !info.contains_key("rate"));

    // The same connection can play something else.
    let from = home.room.count();
    assert_eq!(phone.play(&origin.url("/film.mp4"), 1.0), 200);
    consecutive(&home.room.expect(from, 10));
}

/// Found by QA: a segment that was left while it trickled was never fetched again.
#[test]
fn seeking_back_to_a_segment_that_trickled_recovers() {
    let first = AtomicBool::new(true);
    let origin = Origin::new(move |path, range| match path {
        "/film6.ts" if first.swap(false, Ordering::SeqCst) => healthy(path, range).trickle(2000),
        _ => healthy(path, range),
    });
    let home = home(&[&origin]);
    let room = &home.room;
    let mut phone = home.phone();
    assert_eq!(phone.play(&origin.url("/film.m3u8"), 3.0), 200);
    room.expect(0, 30);
    phone.channel.scrub(13.0).unwrap();
    eventually(Duration::from_secs(2), || {
        origin.hits().contains(&"/film6.ts".to_owned())
    });
    thread::sleep(Duration::from_millis(300));
    phone.channel.scrub(3.0).unwrap();
    // Until that returns, a picture from the old position may still be shown.
    let from = room.count();
    assert!(room.expect(from, 30)[0].abs_diff(90) <= 2);
    phone.channel.scrub(13.0).unwrap();
    let (from, begun) = (room.count(), Instant::now());
    let shown = room.expect(from, 20);
    assert!(shown[0].abs_diff(390) <= 2, "{shown:?}");
    consecutive(&shown[1..]);
    assert!(begun.elapsed() < Duration::from_secs(5));
}

/// Found by QA: playback ended 12 s after a seek although data kept arriving,
/// and FFmpeg waited for a second segment before it showed the first.
#[test]
fn a_seek_waits_for_a_slow_segment_but_not_for_a_trickling_one() {
    let mode = Arc::new(AtomicUsize::new(0));
    let now = mode.clone();
    let origin = Origin::new(move |path, range| {
        let reply = healthy(path, range);
        match now.load(Ordering::SeqCst) {
            1 => reply.throttle(size("long1.ts") / 15),
            2 => reply.trickle(2000),
            _ => reply,
        }
    });
    let home = home(&[&origin]);
    let room = &home.room;
    let mut phone = home.phone();
    // Only the last segment, so neither the one below nor its successor is held.
    assert_eq!(phone.play(&origin.url("/long.m3u8"), 19.0), 200);
    room.expect(0, 10);
    mode.store(1, Ordering::SeqCst);
    phone.channel.scrub(7.0).unwrap();
    let (from, begun) = (room.count(), Instant::now());
    eventually(Duration::from_secs(22), || {
        room.count() >= from + 20 || room.failed().is_some()
    });
    assert_eq!(room.failed(), None, "{:?}", begun.elapsed());
    assert!(begun.elapsed() > Duration::from_secs(13), "not slow enough");
    let shown = room.since(from);
    assert!(shown[0].abs_diff(210) <= 2, "{shown:?}");
    consecutive(&shown[1..]);

    mode.store(2, Ordering::SeqCst);
    phone.channel.scrub(1.0).unwrap();
    let begun = Instant::now();
    eventually(Duration::from_secs(15), || room.failed().is_some());
    assert!(begun.elapsed() > Duration::from_secs(8));
    assert_eq!(room.open.load(Ordering::SeqCst), 0);
}

/// Loading has the same limits, and so has a file.
#[test]
fn a_slow_file_loads_and_plays() {
    let origin = Origin::new(|path, range| healthy(path, range).throttle(SLOW_FILE));
    let home = home(&[&origin]);
    let mut phone = home.phone();
    let begun = Instant::now();
    assert_eq!(phone.play(&origin.url("/film.mp4"), 12.0), 200);
    eventually(Duration::from_secs(50), || {
        home.room.count() >= 10 || home.room.failed().is_some()
    });
    println!("first pictures after {:?}", begun.elapsed());
    assert_eq!(home.room.failed(), None, "{:?}", begun.elapsed());
    assert!(home.room.since(0)[0].abs_diff(360) <= 2);
}

/// Steady data does not buy endless buffering.
#[test]
#[ignore = "takes a minute"]
fn a_source_too_slow_for_any_picture_ends_after_a_minute() {
    let origin = Origin::new(|path, range| match path {
        "/long1.ts" => Reply::ok(&vec![0x47; 400_000]).throttle(4000),
        _ => healthy(path, range),
    });
    let home = home(&[&origin]);
    let room = &home.room;
    let mut phone = home.phone();
    assert_eq!(phone.play(&origin.url("/long.m3u8"), 19.0), 200);
    room.expect(0, 10);
    phone.channel.scrub(7.0).unwrap();
    let begun = Instant::now();
    eventually(Duration::from_secs(63), || room.failed().is_some());
    println!("ended after {:?}", begun.elapsed());
    assert!(begun.elapsed() > Duration::from_secs(58));
    assert_eq!(room.failed(), Some(Reason::Stalled));
    assert_eq!(room.open.load(Ordering::SeqCst), 0);
}

/// Found by QA: twenty seeks while a file trickled used up every connection.
#[test]
fn many_seeks_in_a_trickling_file_leave_room_to_recover() {
    let slow = Arc::new(AtomicBool::new(false));
    let now = slow.clone();
    let origin = Origin::new(move |path, range| match now.load(Ordering::SeqCst) {
        true => healthy(path, range).trickle(100),
        false => healthy(path, range),
    });
    let home = home(&[&origin]);
    let room = &home.room;
    let mut phone = home.phone();
    assert_eq!(phone.play(&origin.url("/film.mp4"), 1.0), 200);
    room.expect(0, 30);
    slow.store(true, Ordering::SeqCst);
    for seek in 0..20 {
        phone.channel.scrub(2.0 + f64::from(seek)).unwrap();
        thread::sleep(Duration::from_millis(400));
    }
    assert_eq!(room.failed(), None);
    slow.store(false, Ordering::SeqCst);
    phone.channel.scrub(5.0).unwrap();
    let (from, begun) = (room.count(), Instant::now());
    let shown = room.expect(from, 10);
    assert!(shown[0].abs_diff(150) <= 2, "{shown:?}");
    assert!(begun.elapsed() < Duration::from_secs(5));
}

#[test]
fn a_failed_replacement_and_a_stop_while_loading_leave_nothing_behind() {
    let origin = Origin::new(|path, range| match path {
        "/gone.m3u8" => Reply::status(403),
        "/slow.m3u8" => Reply::hang(),
        _ => healthy(path, range),
    });
    let home = home(&[&origin]);
    let room = &home.room;
    let mut phone = home.phone();
    assert_eq!(phone.play(&origin.url("/film.mp4"), 0.0), 200);
    room.expect(0, 10);
    assert_eq!(phone.play(&origin.url("/gone.m3u8"), 0.0), 200);
    let from = room.count();
    eventually(Duration::from_secs(3), || {
        room.failed() == Some(Reason::Unavailable)
    });
    thread::sleep(Duration::from_millis(200));
    assert_eq!(room.count(), from, "nothing of the old video");
    assert_eq!(room.open.load(Ordering::SeqCst), 0);

    assert_eq!(phone.play(&origin.url("/slow.m3u8"), 0.0), 200);
    eventually(Duration::from_secs(3), || {
        origin.hits().contains(&"/slow.m3u8".to_owned())
    });
    assert!(!phone.info().ready_to_play);
    let begun = Instant::now();
    phone.channel.stop_playback().unwrap();
    assert!(begun.elapsed() < Duration::from_secs(2));

    assert_eq!(phone.play(&origin.url("/film.m3u8"), 4.0), 200);
    assert!(room.expect(from, 10)[0].abs_diff(120) <= 2);
}

#[test]
fn only_the_sender_that_started_a_video_controls_it() {
    let origin = Origin::new(healthy);
    let home = home(&[&origin]);
    let room = &home.room;
    let url = origin.url("/film.mp4");
    let mut owner = home.phone();
    let mut other = home.phone();
    assert_eq!(
        other.post("/rate?value=1", vec![]),
        400,
        "nothing to control"
    );
    assert_eq!(owner.play(&url, 0.0), 200);
    room.expect(0, 5);
    for (path, status) in [
        ("/rate?value=0", 403),
        ("/scrub?position=9", 403),
        ("/stop", 403),
    ] {
        assert_eq!(other.post(path, vec![]), status, "{path}");
    }
    assert_eq!(other.play(&url, 9.0), 503);
    assert!(other.info().is_idle, "nothing about another sender's video");

    // A second connection of the owner controls the video but does not end it.
    let mut second = home.again(&owner);
    assert_eq!(second.post("/rate?value=0", vec![]), 200);
    assert_eq!(second.post("/rate?value=1", vec![]), 200);
    drop(second);
    drop(other);
    let from = room.count();
    consecutive(&room.expect(from, 20));

    owner.channel.get_ref().shutdown(Shutdown::Both).unwrap();
    eventually(Duration::from_secs(2), || {
        room.open.load(Ordering::SeqCst) == 0
    });
    let mut next = home.phone();
    let from = room.count();
    assert_eq!(next.play(&url, 9.0), 200);
    assert!(room.expect(from, 5)[0].abs_diff(270) <= 1);
}

#[test]
fn claims_only_videos_and_refuses_them_before_pairing() {
    let origin = Origin::new(healthy);
    let home = home(&[&origin]);
    let mut stranger = home.connect();
    let mut ask = |method: &str, path: &str| {
        let request = Request::new(method, path, Protocol::Http, Vec::new());
        stranger.request(request)
    };
    let info: Dictionary = plist::from_bytes(&ask("GET", "/info").unwrap().body).unwrap();
    let features = info["features"].as_unsigned_integer().unwrap();
    assert_eq!(features & 0x211, 0x211, "video, HLS and sound");
    assert_eq!(features & 1 << 7, 0, "no mirroring");
    let refused = ask("POST", "/play").map_or(true, |reply| !reply.is_success());
    assert!(refused);
    assert!(origin.hits().is_empty());
}

#[test]
fn an_older_sender_starts_part_way_through() {
    let origin = Origin::new(healthy);
    let home = home(&[&origin]);
    let mut phone = home.phone();
    let url = origin.url("/film.mp4");
    let body = format!("Content-Location: {url}\r\nStart-Position: 0.5\r\n");
    let mut request = Request::new("POST", "/play", Protocol::Http, body.into_bytes());
    request.headers.set("Content-Type", "text/parameters");
    assert_eq!(phone.channel.request(request).unwrap().status, 200);
    let first = home.room.expect(0, 5)[0];
    assert!(first.abs_diff(SECONDS * RATE / 2) <= 3, "{first}");
    let request = Request::new("GET", "/scrub", Protocol::Http, Vec::new());
    let reply = phone.channel.request(request).unwrap().body;
    let reply = String::from_utf8(reply).unwrap();
    assert!(
        reply.starts_with("duration: 24.") && reply.contains("\r\nposition: 12."),
        "{reply}"
    );
}

#[test]
fn unsafe_sources_are_refused_without_being_contacted() {
    let private = Origin::new(|_, _| Reply::ok(b"secret"));
    let hidden = private.url("/x.m3u8");
    let list = format!("#EXTM3U\n#EXTINF:2,\n{hidden}\n#EXT-X-ENDLIST\n");
    let redirect = hidden.clone();
    let origin = Origin::new(move |path, range| match path {
        "/moved.m3u8" => Reply::redirect(&redirect),
        "/inside.m3u8" => Reply::ok(list.as_bytes()),
        "/locked.m3u8" => {
            Reply::ok(b"#EXTM3U\n#EXT-X-KEY:METHOD=SAMPLE-AES,URI=\"skd://x\"\n#EXTINF:2,\na.ts\n")
        }
        "/huge.m3u8" => Reply::ok(&vec![b'\n'; 3 * 1024 * 1024]),
        _ => healthy(path, range),
    });
    let home = home(&[&origin]);
    let mut phone = home.phone();
    for (url, status) in [
        (hidden.as_str(), 403),
        ("http://169.254.169.254/latest", 403),
        ("http://[::ffff:127.0.0.1]:80/", 403),
        ("file:///etc/passwd", 400),
        ("http://user@example.com/", 400),
    ] {
        assert_eq!(phone.play(url, 0.0), status, "{url}");
    }
    assert_eq!(phone.play(&origin.url("/film.mp4"), -1.0), 400);
    for (path, reason) in [
        ("/moved.m3u8", Reason::Denied),
        ("/inside.m3u8", Reason::Denied),
        ("/locked.m3u8", Reason::Protected),
        ("/huge.m3u8", Reason::TooLarge),
    ] {
        home.room.notices.lock().unwrap().clear();
        assert_eq!(phone.play(&origin.url(path), 0.0), 200, "{path}");
        eventually(Duration::from_secs(5), || home.room.failed().is_some());
        assert_eq!(home.room.failed(), Some(reason), "{path}");
        let code = phone.raw_info()["error"].as_dictionary().unwrap()["code"].clone();
        assert_eq!(code.as_signed_integer(), Some(reason as i64));
    }
    assert!(private.hits().is_empty());
    assert_eq!(phone.play(&origin.url("/film.mp4"), 0.0), 200);
    home.room.expect(0, 5);
}

#[test]
fn a_blocked_display_is_no_progress() {
    let origin = Origin::new(healthy);
    let home = home(&[&origin]);
    let room = &home.room;
    let mut phone = home.phone();
    assert_eq!(phone.play(&origin.url("/film.mp4"), 0.0), 200);
    room.expect(0, 10);
    room.blocked.store(true, Ordering::SeqCst);
    let from = room.count();
    thread::sleep(Duration::from_millis(600));
    let info = phone.info();
    assert_eq!((info.rate, info.ready_to_play), (Some(0.0), true));
    room.blocked.store(false, Ordering::SeqCst);
    let shown = room.expect(from, 10);
    assert_eq!(shown[0], from, "none was lost");
    consecutive(&shown);
    // A pause as long as this is no stall.
    room.blocked.store(true, Ordering::SeqCst);
    eventually(Duration::from_secs(15), || room.failed().is_some());
    assert_eq!(room.failed(), Some(Reason::Stalled));
}

#[test]
fn the_sender_supplies_playlists_that_only_it_can_read() {
    let origin = Origin::new(healthy);
    let home = home(&[&origin]);
    let mut phone = home.phone();
    let list = fs::read_to_string(film().folder.join("film.m3u8")).unwrap();
    let list: String = list
        .lines()
        .map(|line| match line.starts_with('#') {
            true => format!("{line}\n"),
            false => format!("{}\n", origin.url(&format!("/{line}"))),
        })
        .collect();
    let master = "#EXTM3U\n#EXT-X-STREAM-INF:BANDWIDTH=1\nmlhls://localhost/media.m3u8\n";

    // The reverse connection speaks HTTP, as older senders do.
    let mut channel = home.connect();
    let keys = channel
        .verify_stored(&phone.credentials, &mut OsRng)
        .unwrap();
    let mut sealed = EncryptedTransport::new(&keys);
    let (mut socket, _) = channel.into_parts();
    let hello = "POST /reverse HTTP/1.1\r\nUpgrade: PTTH/1.0\r\nConnection: Upgrade\r\n\
                 X-Apple-Purpose: event\r\nContent-Length: 0\r\n\r\n";
    socket
        .write_all(&sealed.seal(hello.as_bytes()).unwrap())
        .unwrap();
    let mut read = move |end: &str| {
        let (mut text, mut chunk) = (String::new(), [0; 4096]);
        while !text.trim_end().ends_with(end) {
            let count = socket.read(&mut chunk).unwrap();
            assert_ne!(count, 0);
            sealed.push(&chunk[..count]);
            while let Some(plain) = sealed.open_next().unwrap() {
                text += std::str::from_utf8(&plain).unwrap();
            }
        }
        text
    };
    assert!(read("PTTH/1.0").starts_with("HTTP/1.1 101 "));

    assert_eq!(phone.play("mlhls://localhost/master.m3u8", 0.0), 200);
    for (url, text) in [
        ("mlhls://localhost/master.m3u8", master),
        ("mlhls://localhost/media.m3u8", list.as_str()),
    ] {
        let event = read("</plist>");
        assert!(event.starts_with("POST /event HTTP/1.1\r\n"));
        let body = event.split_once("\r\n\r\n").unwrap().1;
        let event: Dictionary = plist::from_bytes(body.as_bytes()).unwrap();
        assert_eq!(event["type"].as_string(), Some("unhandledURLRequest"));
        let request = event["request"].as_dictionary().unwrap();
        assert_eq!(request["FCUP_Response_URL"].as_string(), Some(url));
        let id = request["FCUP_Response_RequestID"].clone();
        let answer = |id: Value| {
            let params: Dictionary = [
                ("FCUP_Response_URL".to_owned(), Value::from(url)),
                ("FCUP_Response_RequestID".to_owned(), id),
                ("FCUP_Response_StatusCode".to_owned(), 0.into()),
                (
                    "FCUP_Response_Data".to_owned(),
                    Value::Data(text.as_bytes().to_vec()),
                ),
            ]
            .into_iter()
            .collect();
            binary([
                ("type", "unhandledURLResponse".into()),
                ("params", params.into()),
            ])
        };
        assert_eq!(phone.post("/action", answer(9999.into())), 400);
        assert_eq!(phone.post("/action", answer(id.clone())), 200);
        assert_eq!(phone.post("/action", answer(id)), 400, "only once");
    }
    consecutive(&home.room.expect(0, 10)[1..]);
}

/// Run with `SDL_VIDEODRIVER=dummy SDL_AUDIODRIVER=dummy`, so nothing is seen or heard.
#[test]
#[ignore = "manual, needs ffplay"]
fn ffplay_keeps_up_unseen_through_seeks_and_stops() {
    use openplayd::output::player::Player;

    for name in ["SDL_VIDEODRIVER", "SDL_AUDIODRIVER"] {
        assert_eq!(std::env::var(name).as_deref(), Ok("dummy"), "set {name}");
    }
    let origin = Origin::new(healthy);
    let player = Player::find("ffplay").unwrap();
    let (video, sound) = (player.for_pictures(PICTURE), player.for_sound(None));
    let room = Arc::new(Room::default());
    let home = house(
        &[&origin],
        room.clone(),
        Box::new(move || Ok(Box::new(video.open()?) as Output)),
        Box::new(move || Ok(Box::new(sound.open()?) as Output)),
    );
    let mut phone = home.phone();
    for path in ["/film.mp4", "/film.m3u8"] {
        assert_eq!(phone.play(&origin.url(path), 0.0), 200);
        eventually(Duration::from_secs(5), || {
            home.room.notices.lock().unwrap().last() == Some(&Notice::Ready)
        });
        for target in [2.0, 17.0, 9.0] {
            thread::sleep(Duration::from_secs(1));
            phone.channel.scrub(target).unwrap();
            thread::sleep(Duration::from_secs(2));
            let info = phone.info();
            let played = info.position_seconds.unwrap() - target;
            assert_eq!(info.rate, Some(1.0));
            assert!((1.2..2.1).contains(&played), "{path} {target}: {played}");
        }
        assert_eq!(
            phone.raw_info()["stallCount"].as_unsigned_integer(),
            Some(0)
        );
        let begun = Instant::now();
        phone.channel.stop_playback().unwrap();
        assert!(begun.elapsed() < Duration::from_secs(2));
    }
    assert_eq!(room.failed(), None);
}
