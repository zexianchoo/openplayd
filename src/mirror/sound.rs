//! Receives one mirrored audio stream. It is played as soon as it is in order,
//! without following the sender's clock or the video.
use super::Output;
use crate::media::{
    Audio, AudioFrame, AudioSink, Clock, Config,
    eld::{self, EldDecoder},
    sealed_audio::SealedAudio,
};
use std::{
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
/// Resent packets handled between two reads of the data port.
const RESENT_BURST: usize = 16;

/// Dropping this stops and joins its thread, then closes the output.
pub struct Sound {
    data_port: u16,
    control_port: u16,
    stop: Arc<AtomicBool>,
    worker: Option<JoinHandle<()>>,
}

impl Sound {
    /// Listens beside `control` for packets from the same host. A failure
    /// closes `control`, which ends the whole session.
    pub fn start(control: &TcpStream, keys: &[[u8; 32]], output: Output) -> io::Result<Self> {
        let mut local = control.local_addr()?;
        local.set_port(0);
        let peer = control.peer_addr()?.ip();
        let control = control.try_clone()?;
        Self::spawn(local, peer, keys, output, move || {
            let _ = control.shutdown(Shutdown::Both);
        })
    }

    fn spawn(
        local: SocketAddr,
        peer: IpAddr,
        keys: &[[u8; 32]],
        output: Output,
        failed: impl FnOnce() + Send + 'static,
    ) -> io::Result<Self> {
        let data = UdpSocket::bind(local)?;
        data.set_read_timeout(Some(POLL))?;
        let resent = UdpSocket::bind(local)?;
        resent.set_nonblocking(true)?;
        let (data_port, control_port) = (data.local_addr()?.port(), resent.local_addr()?.port());
        let speaker = Speaker {
            decoder: EldDecoder::new().ok_or(io::ErrorKind::Unsupported)?,
            output,
            frames: 0,
            failure: None,
        };
        let sealed = SealedAudio::new(keys);
        let stop = Arc::new(AtomicBool::new(false));
        let stopped = stop.clone();
        let worker = thread::Builder::new().spawn(move || {
            if receive([data, resent], peer, sealed, speaker, &stopped).is_err() {
                failed();
            }
        })?;
        Ok(Self {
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

/// Decodes frames in playing order.
struct Speaker {
    decoder: EldDecoder,
    output: Output,
    /// Frames that reached this point, including damaged ones.
    frames: u64,
    failure: Option<io::ErrorKind>,
}

impl AudioSink for Speaker {
    fn write(&mut self, frame: AudioFrame) {
        self.frames = self.frames.wrapping_add(1);
        if self.failure.is_none()
            && let Some(pcm) = self.decoder.decode(&frame.payload)
            && let Err(e) = self.output.write_all(&pcm)
        {
            self.failure = Some(e.kind());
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
    use cidermill_airplay::audio::rtp::PacketSealer;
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

    struct Rig {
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
        let sound = Sound::spawn(local, peer.into(), &[KEY], output, move || {
            fail.send(()).unwrap();
        });
        Rig {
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
}
