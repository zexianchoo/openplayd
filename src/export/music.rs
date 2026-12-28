//! Adapters for Music's authorized, ordered stream and Artwork's single M10 decoder.
use super::{Exports, Source, Tap};
use crate::music::{Encoded, Output, Parameter, Pcm, Reply, Sink};
use std::{io, sync::Arc};

impl Exports {
    /// Keep the original checks and playback. No disk work on media callbacks.
    pub fn music(self, output: Output) -> Output {
        let Output { check, open } = output;
        let plan = Arc::new(self);
        Output {
            check,
            open: Box::new(move |owner, expires| {
                let inner = open(owner, expires)?;
                let tap = plan.start(Source::OwnedAudio(0)).ok();
                Ok(Box::new(Music {
                    inner,
                    plan: plan.clone(),
                    tap,
                }))
            }),
        }
    }
}
struct Music {
    inner: Box<dyn Sink>,
    plan: Arc<Exports>,
    tap: Option<Tap>,
}
impl Sink for Music {
    fn encoded(&mut self, unit: Encoded<'_>) {
        if let Some(tap) = &self.tap {
            let _ = tap.alac(
                unit.generation,
                unit.cookie,
                unit.duration_samples,
                unit.bytes,
            );
        }
        self.inner.encoded(unit)
    }
    fn write(&mut self, frame: Pcm<'_>) -> io::Result<()> {
        if let Some(tap) = &self.tap {
            let _ = tap.pcm(frame.generation, frame.timestamp, frame.samples);
        }
        self.inner.write(frame)
    }
    fn reset(&mut self, generation: u64) -> io::Result<()> {
        self.tap = None;
        self.inner.reset(generation)?;
        self.tap = self.plan.start(Source::OwnedAudio(generation)).ok();
        Ok(())
    }
    fn parameter(&mut self, request: Parameter<'_>) -> Reply {
        self.inner.parameter(request)
    }
}

#[cfg(feature = "artwork")]
mod tracks {
    use super::super::{Cover, Track, TrackWriter};
    use crate::output::now_playing::{self as art, Sink};
    /// Use instead of the terminal-only consumer, never as a second decoder.
    pub struct Presentation {
        pub terminal: Option<art::Terminal>,
        pub writer: Option<TrackWriter>,
    }
    impl Sink for Presentation {
        fn present(&mut self, metadata: &art::Metadata, cover: Option<&art::Cover>) {
            if let Some(terminal) = &mut self.terminal {
                terminal.present(metadata, cover)
            }
            if let Some(writer) = &mut self.writer {
                let _ = writer.present(Track {
                    title: metadata.title.as_deref(),
                    artist: metadata.artist.as_deref(),
                    album: metadata.album.as_deref(),
                    cover: cover.map(|c| Cover {
                        width: c.width,
                        height: c.height,
                        encoded: &c.encoded,
                    }),
                });
            }
        }
        fn clear(&mut self) {
            if let Some(terminal) = &mut self.terminal {
                terminal.clear()
            }
            if let Some(writer) = &mut self.writer {
                let _ = writer.present(Track::default());
            }
        }
    }
}
#[cfg(feature = "artwork")]
pub use tracks::Presentation;

#[cfg(test)]
mod tests {
    use super::super::Options;
    use super::*;
    use std::{fs, os::unix::fs::DirBuilderExt};
    struct Null;
    impl Sink for Null {
        fn write(&mut self, _: Pcm<'_>) -> io::Result<()> {
            Ok(())
        }
    }
    #[test]
    fn alac_export_flush_stops_the_old_generation() {
        let path = std::env::temp_dir()
            .canonicalize()
            .unwrap()
            .join(format!("openplayd-music-export-{}", std::process::id()));
        fs::DirBuilder::new().mode(0o700).create(&path).unwrap();
        let options = Options {
            audio_dump: Some(("dump".into(), None)),
            ..Options::default()
        };
        let plan = Arc::new(Exports::new(&path, options, |_| {}).unwrap());
        let mut sink = Music {
            inner: Box::new(Null),
            tap: Some(plan.start(Source::OwnedAudio(0)).unwrap()),
            plan,
        };
        let packet = |generation, bytes| Encoded {
            generation,
            sequence: 0,
            timestamp: 0,
            cookie: [0; 24],
            duration_samples: 352,
            bytes,
        };
        sink.encoded(packet(0, b"first"));
        sink.reset(1).unwrap();
        sink.encoded(packet(0, b"old"));
        sink.encoded(packet(1, b"second"));
        drop(sink);
        assert_eq!(fs::read(path.join("dump.1.alac")).unwrap(), b"first");
        assert_eq!(fs::read(path.join("dump.2.alac")).unwrap(), b"second");
        fs::remove_dir_all(path).unwrap();
    }
}
