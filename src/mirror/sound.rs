//! Receives one mirrored audio stream. Each frame plays once it is in order and
//! the picture from the same moment is on screen.
use super::{
    Output,
    sync::{Lineup, Picture},
};
use crate::media::{
    Audio, AudioFrame, AudioSink, Clock, Config,
    eld::{self, EldDecoder},
    sealed_audio::SealedAudio,
};
use crate::output::gain;
use std::{
    collections::VecDeque,
    io,
    net::{IpAddr, Shutdown, SocketAddr, TcpStream, UdpSocket},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};

/// Longest wait for a packet before checking for a stop or an expired gap.
/// Closing a socket might not wake a blocked read on Windows.
const POLL: Duration = Duration::from_millis(20);
/// Holds back at most 32 frames (about 350 ms), and gives up on a missing one
/// after 100 ms.
const ORDER: Config = Config {
    clock_rate: eld::RATE,
    max_packets: 32,
    max_bytes: 64 * 1024,
    max_wait: Duration::from_millis(100),
};
/// Frames in a row that play nothing before starting again from the next one.
/// Without this, a jump in sequence numbers could mean minutes of silence.
const RESYNC: u32 = 64;
/// Most frames waiting for the picture, about 700 ms. More play early.
const HELD: usize = 64;
/// Once sound has waited for the picture, a frame this overdue is dropped. That
/// happens after a network stall, or when pictures start to arrive sooner. Playing
/// the backlog would leave all later sound behind the picture.
const OVERDUE: Duration = Duration::from_millis(50);
/// Sound that stays overdue this long is slower than the picture, not a backlog.
/// It plays until a frame is early again.
const CATCH_UP: Duration = Duration::from_secs(1);
/// Allow brief jitter around the overdue threshold, but not a second stall.
const LATE_GAP: Duration = Duration::from_millis(200);
/// Resent packets handled between two reads of the data port.
const RESENT_BURST: usize = 16;

/// Dropping this stops and joins its thread, then closes the output.
pub struct Sound {
    pub(super) gain: gain::Control,
    data_port: u16,
    control_port: u16,
    stop: Arc<AtomicBool>,
    worker: Option<JoinHandle<()>>,
}

impl Sound {
    /// Listens beside `control` for packets from the same host. A failure
    /// closes `control`, which ends the whole session.
    pub fn start(
        control: &TcpStream,
        keys: &[[u8; 32]],
        output: Output,
        picture: Picture,
        settings: gain::Settings,
    ) -> io::Result<Self> {
        let mut local = control.local_addr()?;
        local.set_port(0);
        let peer = control.peer_addr()?.ip();
        let control = control.try_clone()?;
        Self::spawn(local, peer, keys, output, picture, settings, move || {
            let _ = control.shutdown(Shutdown::Both);
        })
    }

    fn spawn(
        local: SocketAddr,
        peer: IpAddr,
        keys: &[[u8; 32]],
        output: Output,
        picture: Picture,
        settings: gain::Settings,
        failed: impl FnOnce() + Send + 'static,
    ) -> io::Result<Self> {
        let data = UdpSocket::bind(local)?;
        data.set_read_timeout(Some(POLL))?;
        let resent = UdpSocket::bind(local)?;
        resent.set_nonblocking(true)?;
        let (data_port, control_port) = (data.local_addr()?.port(), resent.local_addr()?.port());
        let speaker = Speaker::new(output, picture, settings)?;
        let gain = speaker.gain.control();
        let sealed = SealedAudio::new(keys);
        let stop = Arc::new(AtomicBool::new(false));
        let stopped = stop.clone();
        let worker = thread::Builder::new().spawn(move || {
            if receive([data, resent], peer, sealed, speaker, &stopped).is_err() {
                failed();
            }
        })?;
        Ok(Self {
            gain,
            data_port,
            control_port,
            stop,
            worker: Some(worker),
        })
    }

    pub fn data_port(&self) -> u16 {
        self.data_port
    }

    pub fn control_port(&self) -> u16 {
        self.control_port
    }
}

impl Drop for Sound {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}

struct Monotonic(Instant);

impl Clock for Monotonic {
    fn now(&self) -> Duration {
        self.0.elapsed()
    }
}

struct Held {
    sample: u32,
    payload: Box<[u8]>,
}

/// Holds frames in playing order until they are due, then decodes them.
struct Speaker {
    gain: gain::Track,
    decoder: EldDecoder,
    output: Output,
    lineup: Lineup,
    held: VecDeque<Held>,
    /// Whether sound arrives before its picture, so that late frames are dropped.
    waits: bool,
    late_since: Option<Instant>,
    last_late: Option<Instant>,
    /// Frames that reached this point, including damaged ones.
    frames: u64,
    failure: Option<io::ErrorKind>,
}

impl AudioSink for Speaker {
    fn write(&mut self, frame: AudioFrame) {
        self.push(
            Held {
                sample: frame.timestamp,
                payload: frame.payload,
            },
            Instant::now,
        );
    }
}

impl Speaker {
    fn new(output: Output, picture: Picture, settings: gain::Settings) -> io::Result<Self> {
        let gain = gain::Track::new(settings);
        gain.enable();
        Ok(Self {
            gain,
            decoder: EldDecoder::new().ok_or(io::ErrorKind::Unsupported)?,
            output,
            lineup: Lineup::new(picture),
            held: VecDeque::new(),
            waits: false,
            late_since: None,
            last_late: None,
            frames: 0,
            failure: None,
        })
    }

    fn push(&mut self, frame: Held, clock: impl Fn() -> Instant) {
        self.frames = self.frames.wrapping_add(1);
        if self.lineup.is_early(frame.sample, clock()) {
            self.waits = true;
            self.late_since = None;
        }
        self.held.push_back(frame);
        self.play(clock);
    }

    /// Plays what is due. Call often, because frames also fall due between packets.
    fn play(&mut self, clock: impl Fn() -> Instant) {
        while let Some(frame) = self.held.front() {
            let now = clock();
            // Preserve the original bound by default. Up to 92 extra AAC
            // frames cover the largest positive operator adjustment (999 ms).
            let extra = (self.lineup.extra_hold().as_millis() as usize * eld::RATE as usize)
                .div_ceil(1000 * eld::FRAME);
            if self.held.len() <= HELD + extra && self.lineup.is_early(frame.sample, now) {
                return;
            }
            let late = self.lineup.is_late(frame.sample, OVERDUE, now);
            if late {
                // Time without any late frame was a stall, not slow sound.
                if self.last_late.is_none_or(|last| now - last > LATE_GAP) {
                    self.late_since = None;
                }
                self.last_late = Some(now);
                if now - *self.late_since.get_or_insert(now) > CATCH_UP {
                    self.waits = false;
                }
            }
            let dropped = self.waits && late;
            #[cfg(unix)]
            if !dropped && let Some((g, tap)) = self.lineup.export() {
                let _ = tap.eld(*g, &frame.payload);
            }
            // A dropped frame is still decoded, because the next one builds on it.
            if self.failure.is_none()
                && let Some(mut pcm) = self.decoder.decode(&frame.payload)
                && !dropped
            {
                #[cfg(unix)]
                if let Some((g, tap)) = self.lineup.export() {
                    let _ = tap.pcm(*g, frame.sample, &pcm);
                }
                if let Err(e) = self.gain.write(&mut self.output, &mut pcm) {
                    self.failure = Some(e.kind());
                } else if let Some(metrics) = self.lineup.metrics() {
                    metrics.pcm(pcm.len());
                }
            }
            self.held.pop_front();
        }
    }
}

fn receive(
    [data, resent]: [UdpSocket; 2],
    peer: IpAddr,
    mut sealed: SealedAudio,
    speaker: Speaker,
    stop: &AtomicBool,
) -> io::Result<()> {
    let clock = Monotonic(Instant::now());
    let mut audio =
        Audio::new(&clock, speaker, ORDER).map_err(|_| io::Error::from(io::ErrorKind::Other))?;
    let (mut played, mut unplayed) = (0, 0);
    // Larger than any datagram, because Windows reports a cut one as an error.
    let mut buffer = vec![0; 64 * 1024];
    while !stop.load(Ordering::SeqCst) {
        let mut frames = match next(&data, peer, &mut buffer)? {
            // A bad packet is dropped: UDP loses and corrupts them anyway.
            Some(packet) => sealed.open(packet).unwrap_or_default(),
            None => Vec::new(),
        };
        for _ in 0..RESENT_BURST {
            let Some(packet) = next(&resent, peer, &mut buffer)? else {
                break;
            };
            if audio.sink_mut().lineup.sync(packet) {
                continue;
            }
            frames.extend(sealed.open_resent(packet).unwrap_or_default());
        }
        for frame in frames {
            // Refusals are late or far ahead, and the count below covers both.
            let _ = audio.push(audio.generation(), frame.rtp());
            unplayed = match audio.sink().frames == played {
                true => unplayed + 1,
                false => 0,
            };
            played = audio.sink().frames;
            if unplayed == RESYNC {
                audio.flush();
                unplayed = 0;
            }
        }
        audio.poll();
        audio.sink_mut().play(Instant::now);
        if let Some(kind) = audio.sink().failure {
            return Err(kind.into());
        }
    }
    Ok(())
}

/// One datagram from `peer`. `None` if there was none, or it came from elsewhere.
fn next<'a>(
    socket: &UdpSocket,
    peer: IpAddr,
    buffer: &'a mut [u8],
) -> io::Result<Option<&'a [u8]>> {
    match socket.recv_from(buffer) {
        Ok((size, from)) if from.ip() == peer => Ok(Some(&buffer[..size])),
        Ok(_) => Ok(None),
        Err(e)
            if matches!(
                e.kind(),
                io::ErrorKind::WouldBlock
                    | io::ErrorKind::TimedOut
                    | io::ErrorKind::Interrupted
                    | io::ErrorKind::ConnectionReset
            ) =>
        {
            Ok(None)
        }
        Err(e) => Err(e),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::media::eld::tests::tones;
    use cidermill_airplay::{
        audio::rtp::{PacketSealer, SyncPacket},
        time::{NtpTimestamp, RtpTimestamp},
    };
    use std::{
        io::Write,
        net::Ipv4Addr,
        sync::mpsc::{self, Receiver, RecvTimeoutError, Sender},
    };

    const WAIT: Duration = Duration::from_secs(5);
    const KEY: [u8; 32] = [7; 32];

    struct Heard(Sender<Vec<u8>>);
    impl Write for Heard {
        fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
            let sent = self.0.send(bytes.to_vec());
            sent.map_err(|_| io::ErrorKind::BrokenPipe)?;
            Ok(bytes.len())
        }
        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }

    #[test]
    fn telemetry_counts_only_complete_mirror_blocks() {
        let metrics = crate::telemetry::Metrics::default();
        let mut picture = Picture::new();
        picture.metrics = Some(metrics.clone());
        let (output, heard) = mpsc::channel();
        let mut speaker =
            Speaker::new(Box::new(Heard(output)), picture, Default::default()).unwrap();
        let block = || Held {
            sample: 0,
            payload: tones()[0].into(),
        };
        speaker.push(block(), Instant::now);
        assert_eq!(heard.try_recv().unwrap().len(), 480 * 4);
        assert_eq!(metrics.snapshot().audio_output_samples_total, 480 * 2);
        drop(heard);
        speaker.push(block(), Instant::now);
        assert_eq!(speaker.failure, Some(io::ErrorKind::BrokenPipe));
        assert_eq!(metrics.snapshot().audio_output_samples_total, 480 * 2);
    }

    struct Rig {
        picture: Picture,
        sound: Sound,
        sender: UdpSocket,
        sealer: PacketSealer,
        heard: Receiver<Vec<u8>>,
        failed: Receiver<()>,
    }

    fn rig(peer: Ipv4Addr) -> Rig {
        let (output, heard) = mpsc::channel();
        let (fail, failed) = mpsc::channel();
        let local = (Ipv4Addr::LOCALHOST, 0).into();
        let output = Box::new(Heard(output));
        let picture = Picture::new();
        let shown = picture.clone();
        let sound = Sound::spawn(
            local,
            peer.into(),
            &[KEY],
            output,
            shown,
            Default::default(),
            move || {
                fail.send(()).unwrap();
            },
        );
        Rig {
            picture,
            sound: sound.unwrap(),
            sender: UdpSocket::bind(local).unwrap(),
            sealer: PacketSealer::new(&KEY),
            heard,
            failed,
        }
    }

    impl Rig {
        fn seal(&mut self, sequence: u16) -> Vec<u8> {
            let tones = tones();
            let mut header = [0; 12];
            header[..2].copy_from_slice(&[0x80, 96]);
            header[2..4].copy_from_slice(&sequence.to_be_bytes());
            header[4..8].copy_from_slice(&(u32::from(sequence) * 480).to_be_bytes());
            let frame = tones[usize::from(sequence) % tones.len()];
            self.sealer.seal(&header, frame).unwrap()
        }

        fn send(&mut self, sequence: u16) {
            let packet = self.seal(sequence);
            self.deliver(&packet, self.sound.data_port());
        }

        fn deliver(&self, packet: &[u8], port: u16) {
            let to = (Ipv4Addr::LOCALHOST, port);
            self.sender.send_to(packet, to).unwrap();
        }

        /// Expects exactly the sound of these frames, in this order.
        fn plays(&self, sequences: &[u16]) {
            let (tones, mut decoder) = (tones(), EldDecoder::new().unwrap());
            for sequence in sequences {
                let frame = tones[usize::from(*sequence) % tones.len()];
                let expected = decoder.decode(frame).unwrap();
                let heard = self.heard.recv_timeout(WAIT).unwrap();
                assert!(heard == expected, "frame {sequence}");
            }
        }
    }

    #[test]
    fn plays_reordered_and_resent_packets_in_order() {
        let mut rig = rig(Ipv4Addr::LOCALHOST);
        for sequence in [0, 2, 1, 4] {
            rig.send(sequence);
        }
        let resent = [&[0x80, 0xd6, 0, 0][..], &rig.seal(3)].concat();
        rig.deliver(&resent, rig.sound.control_port());
        rig.plays(&[0, 1, 2, 3, 4]);
    }

    #[test]
    fn a_lost_or_damaged_packet_does_not_stop_the_sound() {
        let mut rig = rig(Ipv4Addr::LOCALHOST);
        rig.send(0);
        let mut bad = rig.seal(1);
        bad[20] ^= 1;
        rig.deliver(&bad, rig.sound.data_port());
        rig.deliver(&[0x80], rig.sound.control_port());
        rig.send(2);
        rig.plays(&[0, 2]);
    }

    #[test]
    fn plays_again_after_the_sequence_jumps() {
        for start in [20_000, 60_000] {
            let mut rig = rig(Ipv4Addr::LOCALHOST);
            rig.send(0);
            rig.plays(&[0]);
            for offset in 0..=RESYNC as u16 {
                rig.send(start + offset);
            }
            assert!(rig.heard.recv_timeout(WAIT).is_ok(), "{start}");
        }
    }

    #[test]
    fn ignores_other_hosts() {
        let mut rig = rig(Ipv4Addr::new(192, 0, 2, 1));
        rig.send(0);
        let resent = [&[0x80, 0xd6, 0, 0][..], &rig.seal(1)].concat();
        rig.deliver(&resent, rig.sound.control_port());
        let heard = rig.heard.recv_timeout(Duration::from_millis(300));
        assert_eq!(heard, Err(RecvTimeoutError::Timeout));
    }

    /// Without the drop, the backlog would play and all later sound would lag.
    #[test]
    fn sound_catches_up_when_the_first_picture_was_slow() {
        let mut rig = rig(Ipv4Addr::LOCALHOST);
        let now = Instant::now();
        let stamp = |ms: u64| ((100_000 + ms) << 32) / 1000;
        // The first picture took 400 ms longer than the one that follows.
        rig.picture
            .shown(stamp(0), now + Duration::from_millis(400));
        let zero = RtpTimestamp::new(0);
        let ntp = NtpTimestamp::from_bits(stamp(0));
        let sync = SyncPacket::new(true, zero, ntp, zero.wrapping_add(7497));
        rig.deliver(&sync.encode(), rig.sound.control_port());
        thread::sleep(Duration::from_millis(50));
        for sequence in 0..12 {
            rig.send(sequence);
        }
        thread::sleep(Duration::from_millis(150));
        assert!(rig.heard.try_recv().is_err(), "sound did not wait");
        rig.picture.shown(stamp(0), now);
        thread::sleep(Duration::from_millis(100));
        // These cover the first 130 ms from `now`, so most are now overdue.
        let backlog = rig.heard.try_iter().count();
        assert!(backlog < 6, "{backlog} old frames played");
        // Frame 40 is due 435 ms after `now`. Those before it were never sent. Each is
        // sent 200 ms early. On a slow machine, the first ones may be dropped.
        let mut heard = false;
        for sequence in 40..80 {
            let at = now + due(sequence) - 200 * MS;
            thread::sleep(at.saturating_duration_since(Instant::now()));
            rig.send(sequence);
            heard |= rig.heard.try_recv().is_ok();
            assert!(!heard || now.elapsed() >= 430 * MS, "sound did not wait");
        }
        assert!(heard || rig.heard.recv_timeout(WAIT).is_ok());
    }

    #[test]
    fn a_failed_output_is_reported_and_stopping_is_prompt() {
        let mut rig = rig(Ipv4Addr::LOCALHOST);
        rig.heard = mpsc::channel().1;
        rig.send(0);
        rig.failed.recv_timeout(WAIT).unwrap();

        let idle = self::rig(Ipv4Addr::LOCALHOST);
        let start = Instant::now();
        drop(idle.sound);
        assert!(start.elapsed() < Duration::from_secs(2));
        // The output is closed by the time the drop returns.
        assert_eq!(idle.heard.try_recv(), Err(mpsc::TryRecvError::Disconnected));
        assert!(idle.failed.try_recv().is_err());
    }

    const MS: Duration = Duration::from_millis(1);

    /// Frame 0 is due `delay` after the returned time.
    fn timed(delay: Duration) -> (Rig, Instant) {
        let rig = rig(Ipv4Addr::LOCALHOST);
        let now = Instant::now();
        rig.picture.shown(100 << 32, now + delay);
        let zero = RtpTimestamp::new(0);
        let ntp = NtpTimestamp::from_bits(100 << 32);
        let sync = SyncPacket::new(true, zero, ntp, zero.wrapping_add(7497));
        rig.deliver(&sync.encode(), rig.sound.control_port());
        thread::sleep(50 * MS);
        (rig, now)
    }

    fn due(sequence: u16) -> Duration {
        Duration::from_secs_f64(f64::from(sequence) * 480.0 / 44_100.0)
    }

    /// The player cannot make up time, so playing the late part of a burst would
    /// leave all later sound behind the picture.
    #[test]
    fn a_burst_after_a_network_stall_does_not_delay_later_sound() {
        // The oldest frame is overdue by about 130 ms, then by over a second.
        for stall in [400, 1400] {
            let (mut rig, start) = timed(200 * MS);
            for sequence in 0..6 {
                rig.send(sequence);
            }
            rig.heard.recv_timeout(WAIT).unwrap();
            thread::sleep((start + stall * MS).saturating_duration_since(Instant::now()));
            while rig.heard.try_recv().is_ok() {}
            let last = (0..).find(|at| due(*at) > stall * MS).unwrap();
            // The burst, then 40 frames on time. A slow test build can take so long
            // to decode the burst that only the later ones play.
            for sequence in 6..=last + 40 {
                let at = start + due(sequence);
                thread::sleep(at.saturating_duration_since(Instant::now()));
                rig.send(sequence);
            }
            thread::sleep(500 * MS);
            // 200 ms of the burst is still to come, and 50 ms may be late.
            let played = rig.heard.try_iter().count();
            assert!((1..=64).contains(&played), "{stall} ms: {played} played");
        }
    }

    #[test]
    fn sound_that_is_late_from_now_on_still_plays() {
        let (mut rig, start) = timed(200 * MS);
        rig.send(0);
        // Usually plays. A busy machine can make it overdue, and then it is dropped.
        let _ = rig.heard.recv_timeout(300 * MS);
        for sequence in 1..200 {
            let at = start + 400 * MS + due(sequence);
            thread::sleep(at.saturating_duration_since(Instant::now()));
            rig.send(sequence);
        }
        thread::sleep(100 * MS);
        let played = rig.heard.try_iter().count();
        assert!(played >= 60, "{played} played");
    }

    #[test]
    fn frames_past_the_limit_wait_behind_one_that_waits() {
        let (mut rig, start) = timed(500 * MS);
        for sequence in 0..60 {
            rig.send(sequence);
        }
        let mut heard = 0;
        while heard < 60 && rig.heard.recv_timeout(Duration::from_secs(2)).is_ok() {
            // A slow machine may drop some, which only makes the rest later.
            assert!(start.elapsed() >= 500 * MS + due(heard), "{heard}");
            heard += 1;
        }
        assert!(heard >= 30, "{heard} played");
    }

    #[test]
    fn stopping_does_not_wait_for_held_frames() {
        let (mut rig, start) = timed(500 * MS);
        for sequence in 0..60 {
            rig.send(sequence);
        }
        thread::sleep(100 * MS);
        drop(rig.sound);
        // The last frame is due after 1.1 s.
        assert!(start.elapsed() < Duration::from_secs(1));
        assert_eq!(
            rig.heard.try_recv(),
            Err(mpsc::TryRecvError::Disconnected),
            "a held frame played"
        );
    }

    /// Time without sound counted as slow sound, so a second stall
    /// played its whole backlog, and all later sound stayed behind.
    #[test]
    fn a_second_stall_does_not_play_its_backlog() {
        // A scheduler pause longer than OVERDUE must not become a third stall.
        let picture = Picture::new();
        let start = Instant::now();
        picture.shown(100 << 32, start + 200 * MS);
        let (output, heard) = mpsc::channel();
        let mut speaker =
            Speaker::new(Box::new(Heard(output)), picture, Default::default()).unwrap();
        let zero = RtpTimestamp::new(0);
        let sync = SyncPacket::new(
            true,
            zero,
            NtpTimestamp::from_bits(100 << 32),
            zero.wrapping_add(7497),
        );
        assert!(speaker.lineup.sync(&sync.encode()));
        let (tones, mut decoder) = (tones(), EldDecoder::new().unwrap());
        let frame = |sequence: u16| Held {
            sample: u32::from(sequence) * 480,
            payload: tones[usize::from(sequence) % tones.len()].into(),
        };
        for sequence in 0..6 {
            speaker.push(frame(sequence), || start + 50 * MS);
        }
        for sequence in 0..6 {
            assert!(heard.try_recv().is_err(), "early frame {sequence}");
            speaker.play(|| start + 201 * MS + due(sequence));
            let expected = decoder.decode(&frame(sequence).payload).unwrap();
            assert!(heard.try_recv().unwrap() == expected, "frame {sequence}");
        }
        // One overdue frame between stalls, then a burst due by 600 ms.
        speaker.push(frame(6), || start + 600 * MS);
        for sequence in 7..37 {
            speaker.push(frame(sequence), || start + 1700 * MS);
        }
        assert!(speaker.held.is_empty());
        assert_eq!(heard.try_iter().count(), 0, "old frames played");
    }

    /// Each frame under the limit restarted the wait, so sound that
    /// hovered around it lost about half its frames for good.
    #[test]
    fn sound_that_hovers_around_the_limit_still_plays() {
        let (mut rig, start) = timed(200 * MS);
        rig.send(0);
        // Usually plays. A busy machine can make it overdue, and then it is dropped.
        let _ = rig.heard.recv_timeout(300 * MS);
        for sequence in 1..260 {
            let late = if sequence / 8 % 2 == 0 { 30 } else { 80 };
            let at = start + (200 + late) * MS + due(sequence);
            thread::sleep(at.saturating_duration_since(Instant::now()));
            if sequence == 160 {
                rig.heard.try_iter().for_each(drop);
            }
            rig.send(sequence);
        }
        thread::sleep(300 * MS);
        let played = rig.heard.try_iter().count();
        assert!(played >= 90, "{played} of the last 100 played");
    }
}
