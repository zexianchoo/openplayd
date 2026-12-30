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
            "AirPlay receiver in Rust. Independent rewrite of UxPlay.\n"
        )?;
        writeln!(
            out,
            "  Prefix OPTIONS or native receiver modes with --metrics 127.0.0.1:PORT for local GET /metrics"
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
            "  openplayd --native --bind IP:PORT         Test PIN pairing in a terminal without starting playback"
        )?;
        #[cfg(all(feature = "discovery", feature = "mirroring"))]
        writeln!(
            out,
            "  openplayd --music --bind IP:PORT --sound [DEVICE] [--music-sync yes|no|MS]  Play lossless audio using a terminal and ffplay"
        )?;
        #[cfg(all(feature = "discovery", feature = "mirroring", feature = "artwork"))]
        writeln!(
            out,
            "  Append --artwork to --music for optional inline track and cover display in a Unix terminal"
        )?;
        #[cfg(all(feature = "discovery", feature = "mirroring"))]
        writeln!(
            out,
            "  openplayd --mirror --bind IP:PORT [--sound [DEVICE]]  Mirror a screen using a terminal and ffplay\n\
             \x20                                           --sound also plays sound, on the default output or the one with\n\
             \x20                                           exactly this name."
        )?;
        #[cfg(all(feature = "discovery", feature = "mirroring"))]
        writeln!(
            out,
            "  Media: [--takeover] allow another authorized sender to replace active output\n  Media: [--reset SECONDS] authenticated feedback timeout (15 compatibility, 0 off)\n  Media: [--no-freeze] close on offline reset (default)"
        )?;
        #[cfg(feature = "direct")]
        writeln!(
            out,
            "  openplayd --direct --bind IP:PORT [--sound [DEVICE]]  Play videos by URL using a terminal,\n\
             \x20                                           ffmpeg and ffplay. To also accept mirroring, use\n\
             \x20                                           --mirror --bind IP:PORT --direct [--sound [DEVICE]]"
        )?;
        #[cfg(feature = "direct")]
        writeln!(
            out,
            "  Direct HLS: [--hls-aes128] [--hls-player native] [--lang original|fr:es:en]  Overrides LANGUAGE"
        )?;
        #[cfg(feature = "pairing")]
        writeln!(
            out,
            "  openplayd --list-pairings | --forget-pairing HANDLE | --forget-all-pairings"
        )?;
        #[cfg(all(feature = "discovery", feature = "pairing"))]
        writeln!(
            out,
            "    --persistent must immediately follow an enabled native mode, before --bind\n    --name NAME  AirPlay display name (default: openplayd). Place after the mode and optional --persistent, before --bind."
        )?;
        writeln!(
            out,
            "  openplayd --receiver [--check | --simulate-discovery] [OPTIONS]"
        )?;
        writeln!(
            out,
            "    Loopback OPTIONS only. --check validates settings without starting."
        )?;
        writeln!(
            out,
            "    --simulate-discovery tests loopback binds and temporary handoff, no radio."
        )?;
        writeln!(
            out,
            "    -rc FILE -n NAME -nh -m [ID] -p [tcp|udp] [PORTS] -d [1]"
        )?;
        writeln!(
            out,
            "    Check/simulation only: -ble [FILE] -pw [VALUE] -pin [PIN] -allow ID -block ID -restrict [no]"
        )?;
        #[cfg(all(feature = "discovery", feature = "mirroring"))]
        writeln!(
            out,
            "  After --sound [DEVICE]: [--volume 0..1] [--ceiling-db DB] [--gain-db LOW[:HIGH]] [--taper] (default 1, ceiling 0 dB, flat -30:0, no boost)"
        )?;
        #[cfg(all(feature = "discovery", feature = "mirroring"))]
        writeln!(
            out,
            "  Media routing: [--null-sound instead of --sound] [--null-video | --no-video]\n  With audio: [--latency SECONDS] (report only, 0..10, default 0.25)\n  Mirrored audio: [--mirror-sync yes|no|MS] (default yes, -999..999, positive delays sound)"
        )?;
        writeln!(
            out,
            "  --check-video [--mirror-video PROFILE] [--direct-video PROFILE]  Check targets only, no devices or sockets"
        )?;
        writeln!(
            out,
            "  --mirror-video WxH[@Hz][:fps][,overscan]   Mirror request (default 1920x1080@60:30)"
        )?;
        writeln!(
            out,
            "  --direct-video WxH[@Hz][:fps]             Direct output (default 1280x720@60:30)"
        )?;
        writeln!(
            out,
            "  Display targets @120, @144 and @240 fall back to a 60 Hz software target. No display probe or mode change. Video remains limited to 30 fps."
        )?;
        writeln!(
            out,
            "  Video options separated by commas: hflip,vflip,rotate=90|180|270,crop. Direct only: delay=-500..500 ms"
        )?;
        writeln!(
            out,
            "  Renderer: decoder=auto|software (H.264),bt709,rgb=default|full|off. No hardware fallback."
        )?;
        writeln!(
            out,
            "  Display: fullscreen,display=default. Mirror only: reports (sender statistics)."
        )?;
        #[cfg(all(unix, feature = "discovery", feature = "mirroring"))]
        writeln!(
            out,
            "  Mirror or music only: --export-owned-clear DIR [-mp4 [BASE]] [-admp [COUNT] [BASE]] [-artp LOOPBACK:PORT PT]\n  Mirror only: [-vdmp [COUNT] [BASE]] [-vrtp LOOPBACK:PORT PT] [-dacp [FILE]]. Owned, clear media only; off by default."
        )?;
        #[cfg(all(
            unix,
            feature = "discovery",
            feature = "mirroring",
            feature = "artwork"
        ))]
        writeln!(
            out,
            "  Music export suffix: [-ca COVER_FILE] [-md TRACK_FILE]. Use a private directory."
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
    MetricsFailed,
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
    #[cfg(all(feature = "discovery", feature = "pairing"))]
    Pairing(openplayd::native::PinEvent),
    MirrorUsage,
    MusicUsage,
    #[cfg(not(all(feature = "discovery", feature = "mirroring")))]
    MusicUnavailable,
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
    DesktopUnavailable,
    #[cfg(all(feature = "discovery", feature = "mirroring"))]
    VideoStage(openplayd::output::video::renderer::Stage),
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
    write_event(event, io::stderr().lock());
}

#[cfg(all(test, feature = "discovery", feature = "pairing"))]
#[test]
fn pin_events_are_exactly_two_fixed_lines() {
    use openplayd::native::PinEvent;
    let mut bytes = Vec::new();
    for event in [PinEvent::Shown, PinEvent::Ended] {
        write_event(Event::Pairing(event), &mut bytes);
    }
    assert_eq!(
        bytes,
        b"openplayd: pairing: PIN shown\nopenplayd: pairing: ended\n"
    );
}

fn write_event(event: Event, mut output: impl Write) {
    let message = match event {
        Event::Listening(addr) => {
            let _ = writeln!(output, "openplayd: RTSP on {addr}");
            return;
        }
        Event::MetricsFailed => {
            "cannot start metrics: put --metrics 127.0.0.1:PORT or [::1]:PORT before receiver options"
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
        #[cfg(all(feature = "discovery", feature = "pairing"))]
        Event::Pairing(event) => match event {
            openplayd::native::PinEvent::Shown => "pairing: PIN shown",
            openplayd::native::PinEvent::Ended => "pairing: ended",
        },
        Event::MirrorUsage => {
            "usage: openplayd --mirror --bind IP:PORT [--direct] [--sound [DEVICE]]"
        }
        Event::DirectUsage => "usage: openplayd --direct --bind IP:PORT [--sound [DEVICE]]",
        Event::MusicUsage => "usage: openplayd --music --bind IP:PORT --sound [DEVICE]",
        #[cfg(not(all(feature = "discovery", feature = "mirroring")))]
        Event::MusicUnavailable => "standalone ALAC unavailable in this build",
        #[cfg(not(feature = "direct"))]
        Event::DirectUnavailable => "playing videos by URL is unavailable in this build",
        #[cfg(feature = "direct")]
        Event::DecoderMissing => "cannot run ffmpeg (install FFmpeg)",
        #[cfg(feature = "direct")]
        Event::Playback(notice) => playback(notice),
        #[cfg(not(all(feature = "discovery", feature = "mirroring")))]
        Event::MirrorUnavailable => "screen mirroring unavailable in this build",
        #[cfg(all(feature = "discovery", feature = "mirroring"))]
        Event::DesktopUnavailable => "desktop policy unavailable with this player",
        #[cfg(all(feature = "discovery", feature = "mirroring"))]
        Event::VideoStage(stage) => match stage {
            openplayd::output::video::renderer::Stage::Decoder => "video decoder unavailable",
            _ => "video conversion unavailable",
        },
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
