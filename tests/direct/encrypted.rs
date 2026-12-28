//! Owned TS segments only. FFmpeg encrypts the exact bytes it muxed for the
//! clear film, independently of the receiver. All credentials are synthetic.
use super::*;
use std::{collections::HashMap, fmt::Write as _};

const FIRST: &str = "/key?epoch=1&sig=fake%2Bfirst%3D";
const NEXT: &str = "/key?epoch=2&sig=fake%2Fnext%3D";
const KEYS: [u128; 2] = [0x1234_5678_9abc_def0, 0xfedc_ba98_7654_3210];
const IV: u128 = 0x1234_5678_9abc_def0_1122_3344_5566_7788;
const SEQUENCE: u128 = 513;

fn encrypt(file: &str, key: u128, iv: u128) -> Vec<u8> {
    // Data in, data out: no remux, just AES-128-CBC with PKCS#7 padding.
    let result = Command::new("ffmpeg")
        .current_dir(&film().folder)
        .args(["-nostdin", "-v", "quiet", "-f", "data", "-i", file])
        .args(["-map", "0:0", "-c", "copy", "-f", "data"])
        .args(["-encryption_key", &format!("{key:032x}")])
        .args(["-encryption_iv", &format!("{iv:032x}"), "crypto:pipe:1"])
        .output()
        .expect("these tests need ffmpeg");
    assert!(result.status.success(), "ffmpeg crypto output failed");
    assert_eq!(result.stdout.len(), (size(file) / 16 + 1) * 16);
    result.stdout
}

fn fixtures() -> &'static HashMap<String, Vec<u8>> {
    static FILES: OnceLock<HashMap<String, Vec<u8>>> = OnceLock::new();
    FILES.get_or_init(|| {
        let mut files = HashMap::new();
        let source = fs::read_to_string(film().folder.join("film.m3u8")).unwrap();
        let header = format!(
            "#EXTM3U\n#EXT-X-VERSION:5\n#EXT-X-PLAYLIST-TYPE:VOD\n\
             #EXT-X-TARGETDURATION:3\n#EXT-X-MEDIA-SEQUENCE:{SEQUENCE}\n"
        );
        let mut clear = header.clone();
        let mut encrypted = header;
        // Preserve the muxer's actual keyframe intervals, not the nominal 2 s.
        let durations = source.lines().filter(|line| line.starts_with("#EXTINF:"));
        for (index, duration) in durations.take(6).enumerate() {
            match index {
                0 => writeln!(
                    encrypted,
                    "#EXT-X-KEY:METHOD=AES-128,URI=\"{FIRST}\",KEYFORMAT=\"identity\",IV=0x{IV:032x}"
                )
                .unwrap(),
                1 => writeln!(encrypted, "#EXT-X-KEY:METHOD=AES-128,URI=\"{NEXT}\"").unwrap(),
                _ => {}
            }
            let file = format!("film{index}.ts");
            let (key, iv) = if index == 0 {
                (KEYS[0], IV)
            } else {
                (KEYS[1], SEQUENCE + index as u128)
            };
            writeln!(clear, "{duration}\n{file}").unwrap();
            writeln!(encrypted, "{duration}\nsealed{index}.ts").unwrap();
            let bytes = fs::read(film().folder.join(&file)).unwrap();
            files.insert(format!("/{file}"), bytes);
            files.insert(format!("/sealed{index}.ts"), encrypt(&file, key, iv));
        }
        for (name, mut list) in [("/clear.m3u8", clear), ("/sealed.m3u8", encrypted)] {
            list.push_str("#EXT-X-ENDLIST\n");
            files.insert(name.to_owned(), list.into_bytes());
        }
        files
    })
}

fn origin(expired: Arc<AtomicBool>) -> Origin {
    let files = fixtures();
    Origin::new(move |path, _| match path {
        FIRST | NEXT if expired.load(Ordering::SeqCst) => Reply::status(403),
        FIRST => Reply::ok(&KEYS[0].to_be_bytes()),
        NEXT => Reply::ok(&KEYS[1].to_be_bytes()),
        _ => files
            .get(path)
            .map_or_else(|| Reply::status(403), |bytes| Reply::ok(bytes)),
    })
}

// Each window straddles a beep. Pause to isolate the next window from the old
// decoder, and wait for the paused seek's still before resuming either run.
fn journey(phone: &mut Phone, room: &Room, url: &str) -> Vec<(Vec<usize>, Vec<i16>)> {
    let mut windows = Vec::new();
    for target in [1.8, 8.8, 0.8] {
        room.pcm.lock().unwrap().clear();
        let from = room.count();
        if windows.is_empty() {
            assert_eq!(phone.play(url, target), 200);
        } else {
            phone.channel.scrub(target).unwrap();
            room.expect(from, 1);
            phone.channel.set_rate(1.0).unwrap();
        }
        let frames = room.expect(from, 12);
        phone.channel.set_rate(0.0).unwrap();
        assert!(frames[0].abs_diff((target * RATE as f64) as usize) <= 2);
        consecutive(&frames[1..]);
        let pcm = room.pcm.lock().unwrap();
        let samples = pcm.get(..14_700).expect("one third second of 44.1 kHz PCM");
        assert!(samples.iter().any(|s| s.unsigned_abs() > 6000));
        windows.push((frames[..12].to_vec(), samples.to_vec()));
    }
    windows
}

#[test]
fn encrypted_hls_matches_clear_across_rotation_and_both_seek_directions() {
    let origin = origin(Arc::default());
    let home = configured(&[&origin], Hls::default().with_aes128());
    let mut phone = home.phone();
    let room = &home.room;
    let clear = journey(&mut phone, room, &origin.url("/clear.m3u8"));
    let sealed = journey(&mut phone, room, &origin.url("/sealed.m3u8"));
    for ((video, audio), (reference, pcm)) in sealed.iter().zip(&clear) {
        assert_eq!(video, reference);
        assert!(audio == pcm, "decoded PCM differs from clear");
    }
    let hits = origin.hits();
    for key in [FIRST, NEXT] {
        assert!(hits.iter().any(|hit| hit == key), "signed key not fetched");
    }
    assert_eq!(room.failed(), None);
    let from = room.count();
    phone.channel.set_rate(1.0).unwrap();
    room.expect(from, 3);
    let begun = Instant::now();
    phone.channel.stop_playback().unwrap();
    assert!(begun.elapsed() < Duration::from_secs(2));
    assert_eq!(room.open.load(Ordering::SeqCst), 0);
    assert!(phone.info().is_idle);
}

fn refused(phone: &mut Phone, room: &Room, url: &str) {
    room.notices.lock().unwrap().clear();
    assert_eq!(phone.play(url, 0.0), 200);
    eventually(Duration::from_secs(5), || room.failed().is_some());
    let info = phone.raw_info();
    assert_eq!(info["readyToPlay"].as_boolean(), Some(false));
    assert!(info.contains_key("error") && !info.contains_key("rate"));
    assert_eq!(room.open.load(Ordering::SeqCst), 0);
}

#[test]
fn encrypted_hls_replacement_cannot_reuse_an_expired_key() {
    let expired = Arc::new(AtomicBool::new(false));
    let origin = origin(expired.clone());
    let home = configured(&[&origin], Hls::default().with_aes128());
    let mut phone = home.phone();
    let room = &home.room;
    let url = origin.url("/sealed.m3u8");
    assert_eq!(phone.play(&url, 0.0), 200);
    room.expect(0, 5);
    phone.channel.set_rate(0.0).unwrap();
    let before = (room.count(), room.samples.load(Ordering::SeqCst));
    let requests = origin.hits().len();
    expired.store(true, Ordering::SeqCst);
    refused(&mut phone, room, &url);
    assert!(origin.hits()[requests..].iter().any(|hit| hit == FIRST));
    assert_eq!((room.count(), room.samples.load(Ordering::SeqCst)), before);

    // Same owner, different clip position. No old pictures or stuck outputs.
    assert_eq!(phone.play(&origin.url("/clear.m3u8"), 5.0), 200);
    let frames = room.expect(before.0, 6);
    assert!(frames[0].abs_diff(5 * RATE) <= 2);
    consecutive(&frames[1..]);
    assert!(room.samples.load(Ordering::SeqCst) > before.1);
    phone.channel.stop_playback().unwrap();
    assert_eq!(room.open.load(Ordering::SeqCst), 0);
}

#[test]
fn encrypted_hls_verbose_host_logging_refuses_before_contact() {
    // The log facade is process-global. Never change it under another test.
    const CHILD: &str = "OPENPLAYD_TEST_VERBOSE_HOST";
    if std::env::var_os(CHILD).is_none() {
        let status = Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "encrypted::encrypted_hls_verbose_host_logging_refuses_before_contact",
            ])
            .env(CHILD, "1")
            .status()
            .unwrap();
        assert!(status.success());
        return;
    }
    let origin = Origin::new(|_, _| Reply::status(403));
    let home = configured(&[&origin], Hls::default().with_aes128());
    let mut phone = home.phone();
    log::set_max_level(log::LevelFilter::Trace);
    refused(
        &mut phone,
        &home.room,
        &origin.url("/film.m3u8?token=fixture"),
    );
    assert_eq!(home.room.failed(), Some(Reason::Denied));
    assert!(origin.hits().is_empty());
    assert_eq!(log::max_level(), log::LevelFilter::Trace);
}

#[test]
fn encrypted_hls_stop_while_authorizing_releases_output_and_allows_replay() {
    let files = fixtures();
    let (signal, started) = mpsc::channel();
    let first = AtomicBool::new(true);
    let origin = Origin::new(move |path, _| match path {
        FIRST if first.swap(false, Ordering::SeqCst) => {
            signal.send(()).unwrap();
            Reply::hang()
        }
        FIRST => Reply::ok(&KEYS[0].to_be_bytes()),
        NEXT => Reply::ok(&KEYS[1].to_be_bytes()),
        _ => files
            .get(path)
            .map_or_else(|| Reply::status(404), |data| Reply::ok(data)),
    });
    let home = configured(&[&origin], Hls::default().with_aes128());
    let mut phone = home.phone();
    let url = origin.url("/sealed.m3u8");
    assert_eq!(phone.play(&url, 0.0), 200);
    started.recv_timeout(Duration::from_secs(5)).unwrap();
    let stop = Instant::now();
    phone.channel.stop_playback().unwrap();
    assert!(stop.elapsed() < Duration::from_secs(2));
    assert_eq!(home.room.open.load(Ordering::SeqCst), 0);
    assert_eq!(home.room.count(), 0);
    assert_eq!(home.room.samples.load(Ordering::SeqCst), 0);
    assert!(phone.info().is_idle);
    assert_eq!(phone.play(&url, 0.0), 200);
    assert!(home.room.expect(0, 5)[0] <= 2);
    assert_eq!(home.room.failed(), None);
    phone.channel.stop_playback().unwrap();
}

#[test]
fn encrypted_hls_is_off_by_default_and_never_fetches_drm_keys() {
    let files = fixtures();
    let origin = Origin::new(move |path, _| {
        let attributes = match path {
            "/sealed.m3u8" => return Reply::ok(&files[path]),
            "/sample.m3u8" => "METHOD=SAMPLE-AES",
            "/format.m3u8" => "METHOD=AES-128,KEYFORMAT=\"com.apple.streamingkeydelivery\"",
            _ => return Reply::status(403),
        };
        let list = format!(
            "#EXTM3U\n#EXT-X-VERSION:5\n#EXT-X-TARGETDURATION:2\n\
             #EXT-X-KEY:{attributes},URI=\"{FIRST}\"\n#EXTINF:2,\nsealed0.ts\n#EXT-X-ENDLIST\n"
        );
        Reply::ok(list.as_bytes())
    });
    let disabled = home(&[&origin]);
    refused(
        &mut disabled.phone(),
        &disabled.room,
        &origin.url("/sealed.m3u8"),
    );
    let enabled = configured(&[&origin], Hls::default().with_aes128());
    let mut phone = enabled.phone();
    for path in ["/sample.m3u8", "/format.m3u8"] {
        refused(&mut phone, &enabled.room, &origin.url(path));
    }
    for room in [&disabled.room, &enabled.room] {
        assert_eq!(room.count(), 0);
        assert_eq!(room.samples.load(Ordering::SeqCst), 0);
    }
    // Do not print the request list on failure: a bug could put a signed URI in it.
    assert!(origin.hits() == ["/sealed.m3u8", "/sample.m3u8", "/format.m3u8"]);
}
