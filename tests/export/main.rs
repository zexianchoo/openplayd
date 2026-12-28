#![cfg(unix)]
mod decode;
mod dump;
mod rtp;
mod sidecar;
use openplayd::export::*;
use std::{
    env, fs,
    os::unix::fs::{DirBuilderExt, PermissionsExt, symlink},
    path::PathBuf,
    sync::atomic::{AtomicUsize, Ordering},
};
struct Files(PathBuf);
impl Files {
    fn new() -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let path = env::temp_dir().canonicalize().unwrap().join(format!(
            "openplayd-export-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::DirBuilder::new().mode(0o700).create(&path).unwrap();
        Self(path)
    }
    fn read(&self, name: &str) -> Vec<u8> {
        let path = self.0.join(name);
        assert_eq!(
            fs::metadata(&path).unwrap().permissions().mode() & 0o777,
            0o600
        );
        fs::read(path).unwrap()
    }
    fn count(&self) -> usize {
        self.0.read_dir().unwrap().count()
    }
}
impl Drop for Files {
    fn drop(&mut self) {
        fs::remove_dir_all(&self.0).unwrap()
    }
}
const AUDIO: Source = Source::OwnedAudio(9);
fn aac() -> Format<'static> {
    Format {
        video: None,
        audio: Some(Audio::Aac),
    }
}
#[test]
fn recording_is_explicit_scoped_and_atomic() {
    let dir = Files::new();
    for src in [Source::Unauthorized, Source::Protected, Source::DirectHls] {
        assert!(Recorder::new(src, &dir.0, "recording", Limits::default()).is_err())
    }
    assert!(Recorder::new(AUDIO, &dir.0, "../canary", Limits::default()).is_err());
    let mut rec = Recorder::new(AUDIO, &dir.0, "recording", Limits::default()).unwrap();
    assert_eq!(rec.configure(8, aac()), Err(Error::Stale));
    rec.configure(9, aac()).unwrap();
    rec.audio(9, 1024, &[1, 2]).unwrap();
    assert!(!dir.0.join("recording.1.aac.mp4").exists());
    rec.finish().unwrap();
    let mp4 = dir.read("recording.1.aac.mp4");
    assert_eq!(&mp4[4..8], b"ftyp");
    assert!(mp4.windows(4).any(|w| w == b"moov"));
    assert_eq!(dir.count(), 1);
    symlink("recording.1.aac.mp4", dir.0.join("canary.1.aac.mp4")).unwrap();
    for name in ["recording", "canary"] {
        let mut rec = Recorder::new(AUDIO, &dir.0, name, Limits::default()).unwrap();
        rec.configure(9, aac()).unwrap();
        rec.audio(9, 1024, &[1]).unwrap();
        assert!(rec.finish().is_err());
    }
    assert_eq!(mp4, dir.read("recording.1.aac.mp4"));
    assert_eq!(dir.count(), 2);
}
#[test]
fn trailer_quota_failure_preserves_completed_recording() {
    let dir = Files::new();
    let mut rec = Recorder::new(
        AUDIO,
        &dir.0,
        "clip",
        Limits {
            bytes: 1100,
            ..Limits::default()
        },
    )
    .unwrap();
    rec.configure(9, aac()).unwrap();
    rec.audio(9, 1024, &[0; 12]).unwrap();
    rec.configure(
        9,
        Format {
            audio: Some(Audio::Alac(&[
                0, 0, 16, 0, 0, 16, 40, 10, 14, 2, 0, 255, 0, 0, 64, 4, 0, 21, 136, 128, 0, 0, 172,
                68,
            ])),
            video: None,
        },
    )
    .unwrap();
    rec.audio(9, 1024, &[0; 12]).unwrap();
    assert_eq!(rec.finish(), Err(Error::Limit));
    assert_eq!(dir.count(), 1);
    dir.read("clip.1.aac.mp4");
}

#[test]
fn oversize_aborts_route_without_waiting_for_teardown() {
    let files = Files::new();
    let (tx, rx) = std::sync::mpsc::channel();
    let options = Options {
        audio_dump: Some(("dump".into(), None)),
        ..Options::default()
    };
    let plan = Exports::new(&files.0, options, move |e| {
        let _ = tx.send(e);
    })
    .unwrap();
    let tap = plan.start(AUDIO).unwrap();
    tap.alac(9, [0; 24], 352, &vec![1; 1024 * 1024 + 1])
        .unwrap();
    assert_eq!(
        rx.recv_timeout(std::time::Duration::from_secs(3)),
        Ok(Error::Limit)
    );
    assert_eq!(files.count(), 0);
    drop(tap);
}
