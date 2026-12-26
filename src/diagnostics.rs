use std::{
    io::{self, Write},
    net::SocketAddr,
};

pub fn information(help: bool) -> io::Result<()> {
    let mut out = io::stdout().lock();
    writeln!(out, "openplayd {}", env!("CARGO_PKG_VERSION"))?;
    if help {
        writeln!(
            out,
            "Independent Rust rewrite of UxPlay. No verified Apple device support.\n"
        )?;
        writeln!(
            out,
            "  openplayd [--port PORT]                   Loopback OPTIONS probe (default 7000)"
        )?;
        writeln!(
            out,
            "  openplayd --receive l16 PORT [--sessions N]  Stereo 44.1 kHz s16be, 1-1000 sessions"
        )?;
        writeln!(
            out,
            "  openplayd --receive h264 PORT              H.264 Annex B, one publisher"
        )?;
        writeln!(
            out,
            "  openplayd --hls PATH                       Local clear VOD to MPEG-TS"
        )?;
        #[cfg(feature = "discovery")]
        writeln!(
            out,
            "  openplayd --advertise --bind IP:PORT      Advertise OPTIONS on a trusted LAN"
        )?;
        #[cfg(all(feature = "discovery", feature = "pairing"))]
        writeln!(
            out,
            "  openplayd --native --bind IP:PORT         Experimental PIN pairing only, needs a terminal"
        )?;
        #[cfg(all(feature = "discovery", feature = "mirroring"))]
        writeln!(
            out,
            "  openplayd --mirror --bind IP:PORT [--sound [DEVICE]]  Experimental mirroring, needs a terminal and ffplay\n\
             \x20                                           --sound also plays sound, on the default output or the one with\n\
             \x20                                           exactly this name. A test build has received it from one Mac"
        )?;
        #[cfg(feature = "direct")]
        writeln!(
            out,
            "  openplayd --direct --bind IP:PORT [--sound [DEVICE]]  Experimental clear videos by URL, needs a terminal,\n\
             \x20                                           ffmpeg and ffplay. No Apple device has tried it. For both, use\n\
             \x20                                           --mirror --bind IP:PORT --direct [--sound [DEVICE]]"
        )?;
        writeln!(out, "  openplayd -h, --help | -v, --version")?;
        writeln!(
            out,
            "\nUse port 0 for an available port. Redirect binary media stdout to a file or decoder."
        )?;
    }
    out.flush()
}

// Keep raw arguments, sender data and OS error text out of the logging API.
pub enum Event {
    Listening(SocketAddr),
    Usage,
    PortInUse,
    BindFailed,
    ListenerFailed,
    WorkerFailed,
    ConnectionFailed,
    SignalFailed,
    NativeUsage,
    NativeUnavailable,
    #[cfg(all(feature = "discovery", feature = "pairing"))]
    NeedsTerminal,
    MirrorUsage,
    DirectUsage,
    #[cfg(not(feature = "direct"))]
    DirectUnavailable,
    #[cfg(feature = "direct")]
    DecoderMissing,
    #[cfg(feature = "direct")]
    Playback(openplayd::direct::Notice),
    #[cfg(not(all(feature = "discovery", feature = "mirroring")))]
    MirrorUnavailable,
    #[cfg(all(feature = "discovery", feature = "mirroring"))]
    PlayerMissing,
    #[cfg(all(feature = "discovery", feature = "mirroring"))]
    SoundUnavailable,
    #[cfg(all(feature = "discovery", feature = "mirroring"))]
    SoundCheckFailed,
    #[cfg(all(feature = "discovery", feature = "mirroring"))]
    SoundNotSelectable,
    #[cfg(feature = "discovery")]
    DiscoveryFailed,
    #[cfg(feature = "discovery")]
    LanBlocked,
    #[cfg(feature = "discovery")]
    InterfaceFailed,
    #[cfg(feature = "discovery")]
    WithdrawalFailed,
}

pub fn stderr(event: Event) {
    let mut output = io::stderr().lock();
    let message = match event {
        Event::Listening(addr) => {
            let _ = writeln!(output, "openplayd: RTSP on {addr}");
            return;
        }
        Event::Usage => "usage: openplayd [--port PORT]",
        Event::PortInUse => "port in use",
        Event::BindFailed => "cannot bind loopback listener",
        Event::ListenerFailed => "listener failed",
        Event::WorkerFailed => "cannot start connection worker",
        Event::ConnectionFailed => "RTSP connection failed",
        Event::SignalFailed => "cannot install Ctrl+C handler",
        Event::NativeUsage => "usage: openplayd --native --bind IP:PORT",
        Event::NativeUnavailable => "native pairing unavailable",
        #[cfg(all(feature = "discovery", feature = "pairing"))]
        Event::NeedsTerminal => "run this in a terminal, which is where it shows the pairing PIN",
        Event::MirrorUsage => {
            "usage: openplayd --mirror --bind IP:PORT [--direct] [--sound [DEVICE]]"
        }
        Event::DirectUsage => "usage: openplayd --direct --bind IP:PORT [--sound [DEVICE]]",
        #[cfg(not(feature = "direct"))]
        Event::DirectUnavailable => "playing videos by URL is unavailable in this build",
        #[cfg(feature = "direct")]
        Event::DecoderMissing => "cannot run ffmpeg (install FFmpeg)",
        #[cfg(feature = "direct")]
        Event::Playback(notice) => playback(notice),
        #[cfg(not(all(feature = "discovery", feature = "mirroring")))]
        Event::MirrorUnavailable => "screen mirroring unavailable in this build",
        #[cfg(all(feature = "discovery", feature = "mirroring"))]
        Event::PlayerMissing => "cannot run ffplay (install FFmpeg)",
        #[cfg(all(feature = "discovery", feature = "mirroring"))]
        Event::SoundUnavailable => {
            "cannot open the sound output (a chosen name must match exactly)"
        }
        #[cfg(all(feature = "discovery", feature = "mirroring"))]
        Event::SoundCheckFailed => "ffplay failed while checking the sound output",
        #[cfg(all(feature = "discovery", feature = "mirroring"))]
        Event::SoundNotSelectable => "this ffplay ignores the chosen sound output",
        #[cfg(feature = "discovery")]
        Event::DiscoveryFailed => "cannot start advertised listener",
        #[cfg(feature = "discovery")]
        Event::LanBlocked => {
            "cannot announce on the LAN (macOS: allow Local Network access for the app running this)"
        }
        #[cfg(feature = "discovery")]
        Event::InterfaceFailed => "advertised interface unavailable",
        #[cfg(feature = "discovery")]
        Event::WithdrawalFailed => "service withdrawal failed",
    };
    let _ = writeln!(output, "openplayd: {message}");
}

#[cfg(feature = "direct")]
fn playback(notice: openplayd::direct::Notice) -> &'static str {
    use openplayd::direct::{Notice, Reason};
    match notice {
        Notice::Loading => "video: loading",
        Notice::Ready => "video: ready",
        Notice::Buffering => "video: buffering",
        Notice::Ended => "video: ended",
        Notice::Stopped => "video: stopped",
        Notice::Failed(reason) => match reason {
            Reason::Denied => "video failed: its address is not allowed",
            Reason::Unavailable => "video failed: the source did not answer or refused",
            Reason::Unsupported => "video failed: live or unsupported format",
            Reason::Protected => "video failed: it is protected",
            Reason::TooLarge => "video failed: the source sent too much",
            Reason::Stalled => "video failed: nothing new arrived for too long",
            Reason::Decoder => "video failed: ffmpeg could not decode it",
            Reason::Output => "video failed: a player closed or did not open",
        },
    }
}
