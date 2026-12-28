//! Desktop policy for an explicitly supplied backend. The receiver never
//! discovers a display or changes a system setting. Keep this object alongside
//! the receiver, not inside an individual media session.
use super::ownership::{Generation, OutputGate, Route};
use std::io;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Inhibition {
    #[default]
    Disabled,
    Video,
    Receiver,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct DesktopPolicy {
    /// Keep an empty surface available after a normal stop.
    pub retain: bool,
    /// Only an offline reset may leave a picture on the surface.
    pub freeze_offline: bool,
    pub inhibition: Inhibition,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stop {
    Normal,
    Offline,
    Failure,
}

/// Resource handles close/release exactly once on drop. An unsupported service
/// must return `io::ErrorKind::Unsupported`, not a dummy successful lease.
pub trait Backend {
    type Surface;
    type Inhibitor;

    fn open(&mut self) -> io::Result<Self::Surface>;
    fn clear(&mut self, surface: &mut Self::Surface) -> io::Result<()>;
    fn inhibit(&mut self) -> io::Result<Self::Inhibitor>;
}

pub struct Desktop<B: Backend> {
    gate: OutputGate,
    policy: DesktopPolicy,
    owner: Option<Generation>,
    surface: Option<B::Surface>,
    inhibitor: Option<B::Inhibitor>,
    backend: B,
    closed: bool,
}

impl<B: Backend> Desktop<B> {
    pub fn new(gate: OutputGate, policy: DesktopPolicy, mut backend: B) -> io::Result<Self> {
        let inhibitor = match policy.inhibition {
            Inhibition::Receiver => Some(backend.inhibit()?),
            _ => None,
        };
        Ok(Self {
            gate,
            policy,
            owner: None,
            surface: None,
            inhibitor,
            backend,
            closed: false,
        })
    }

    /// Bind at synchronous output open, before queueing any work. Store the
    /// returned generation on the output, never look it up at completion time.
    /// The receiver and desktop must share the same gate.
    pub fn begin_current(&mut self) -> io::Result<Generation> {
        let generation = self
            .gate
            .snapshot()
            .map_err(|_| io::ErrorKind::BrokenPipe)?
            .ok_or(io::ErrorKind::NotConnected)?;
        self.begin(&generation)?;
        Ok(generation)
    }

    /// Call on every admission, even for sound alone. Clear retained pixels
    /// before passing the surface to a different generation. A failed clear
    /// closes the surface, never reusing it with stale pixels.
    pub fn begin(&mut self, generation: &Generation) -> io::Result<()> {
        if self.closed || !self.gate.current(generation) {
            return Err(io::ErrorKind::NotConnected.into());
        }
        if self.owner.as_ref() == Some(generation) {
            return Ok(());
        }
        self.end_video();
        self.clear()?;
        self.owner = Some(generation.clone());
        Ok(())
    }

    /// Video-only inhibition starts with presentation, never buffering, setup
    /// or music. No callback may draw after stop, takeover or shutdown.
    pub fn present(
        &mut self,
        generation: &Generation,
        draw: impl FnOnce(&mut B::Surface) -> io::Result<()>,
    ) -> io::Result<()> {
        if self.owner.as_ref() != Some(generation)
            || !self.gate.current(generation)
            || self.gate.active() == Some(Route::Music)
        {
            return Err(io::ErrorKind::NotConnected.into());
        }
        let result = (|| {
            if self.surface.is_none() {
                self.surface = Some(self.backend.open()?);
            }
            if self.policy.inhibition == Inhibition::Video && self.inhibitor.is_none() {
                self.inhibitor = Some(self.backend.inhibit()?);
            }
            if !self.gate.current(generation) {
                return Err(io::ErrorKind::NotConnected.into());
            }
            draw(self.surface.as_mut().ok_or(io::ErrorKind::NotConnected)?)
        })();
        if result.is_err() {
            self.end_video();
            self.surface = None;
        }
        result
    }

    /// End the desktop part of the session before dropping its output lease.
    /// A stale stop must never clear a newer owner's surface.
    pub fn stop(&mut self, generation: &Generation, reason: Stop) -> io::Result<()> {
        if self.owner.as_ref() != Some(generation) {
            return Ok(());
        }
        self.end_video();
        if reason == Stop::Offline && self.policy.freeze_offline {
            return Ok(());
        }
        if self.policy.retain && reason != Stop::Failure {
            self.clear()
        } else {
            self.surface = None;
            Ok(())
        }
    }

    fn end_video(&mut self) {
        self.owner = None;
        if self.policy.inhibition == Inhibition::Video {
            self.inhibitor = None;
        }
    }

    fn clear(&mut self) -> io::Result<()> {
        if let Some(mut surface) = self.surface.take() {
            self.backend.clear(&mut surface)?;
            self.surface = Some(surface);
        }
        Ok(())
    }

    pub fn shutdown(&mut self) {
        self.closed = true;
        self.owner = None;
        self.surface = None;
        self.inhibitor = None;
    }
}

impl<B: Backend> Drop for Desktop<B> {
    fn drop(&mut self) {
        self.shutdown();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::session::ownership::{OutputLease, Ownership};
    use std::{
        cell::Cell,
        net::{TcpListener, TcpStream},
        rc::Rc,
        time::{Duration, Instant},
    };

    #[derive(Default, Clone)]
    struct Fake {
        surfaces: Rc<Cell<usize>>,
        leases: Rc<Cell<usize>>,
        opened: Rc<Cell<usize>>,
        fail_open: bool,
        fail_clear: bool,
        unavailable: bool,
    }

    struct Count(Rc<Cell<usize>>);
    impl Count {
        fn acquire(counter: &Rc<Cell<usize>>) -> Self {
            assert_eq!(counter.replace(1), 0);
            Self(counter.clone())
        }
    }
    impl Drop for Count {
        fn drop(&mut self) {
            assert_eq!(self.0.replace(0), 1);
        }
    }

    struct Surface {
        _handle: Count,
        id: usize,
        pixel: u8,
    }

    impl Backend for Fake {
        type Surface = Surface;
        type Inhibitor = Count;
        fn open(&mut self) -> io::Result<Surface> {
            if self.fail_open {
                return Err(io::ErrorKind::BrokenPipe.into());
            }
            self.opened.set(self.opened.get() + 1);
            Ok(Surface {
                _handle: Count::acquire(&self.surfaces),
                id: self.opened.get(),
                pixel: 0,
            })
        }
        fn clear(&mut self, surface: &mut Surface) -> io::Result<()> {
            if self.fail_clear {
                return Err(io::ErrorKind::BrokenPipe.into());
            }
            surface.pixel = 0;
            Ok(())
        }
        fn inhibit(&mut self) -> io::Result<Count> {
            if self.unavailable {
                return Err(io::ErrorKind::Unsupported.into());
            }
            Ok(Count::acquire(&self.leases))
        }
    }

    fn claim(gate: &OutputGate, route: Route) -> OutputLease {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let _client = TcpStream::connect(listener.local_addr().unwrap()).unwrap();
        let socket = listener.accept().unwrap().0;
        gate.claim(route, &socket, Instant::now() + Duration::from_secs(10))
            .unwrap()
    }

    #[test]
    fn retain_and_freeze_are_independent_and_never_leak_to_a_new_owner() {
        for retain in [false, true] {
            for freeze_offline in [false, true] {
                let gate = OutputGate::new(Ownership::Hold);
                let fake = Fake::default();
                let policy = DesktopPolicy {
                    retain,
                    freeze_offline,
                    inhibition: Inhibition::Video,
                };
                let mut desk = Desktop::new(gate.clone(), policy, fake.clone()).unwrap();
                let a = claim(&gate, Route::Direct);
                let old = desk.begin_current().unwrap();
                assert_eq!(old, a.generation());
                assert_eq!(fake.leases.get(), 0);
                desk.present(&old, |s| {
                    s.pixel = 7;
                    Ok(())
                })
                .unwrap();
                assert_eq!(fake.leases.get(), 1);
                desk.stop(&old, Stop::Offline).unwrap();
                drop(a);
                assert_eq!(fake.leases.get(), 0);
                assert_eq!(fake.surfaces.get(), usize::from(retain || freeze_offline));
                assert_eq!(
                    desk.surface.as_ref().is_some_and(|s| s.pixel == 7),
                    freeze_offline
                );
                let b = claim(&gate, Route::Mirror);
                let next = b.generation();
                desk.begin(&next).unwrap();
                assert!(desk.present(&old, |_| panic!("stale draw")).is_err());
                desk.present(&next, |s| {
                    assert_eq!(s.id, if retain || freeze_offline { 1 } else { 2 });
                    assert_eq!(s.pixel, 0);
                    s.pixel = 9;
                    Ok(())
                })
                .unwrap();
                desk.stop(&old, Stop::Failure).unwrap();
                assert_eq!(desk.surface.as_ref().unwrap().pixel, 9);
                desk.stop(&next, Stop::Normal).unwrap();
                assert_eq!(fake.surfaces.get(), usize::from(retain));
                assert_eq!(fake.leases.get(), 0);
                assert!(desk.surface.as_ref().is_none_or(|s| s.pixel == 0));
                desk.shutdown();
                desk.shutdown();
                assert!(desk.begin(&next).is_err());
                assert_eq!(fake.surfaces.get(), 0);
            }
        }
    }

    #[test]
    fn music_failure_and_shutdown_respect_lease_scopes() {
        for inhibition in [
            Inhibition::Disabled,
            Inhibition::Video,
            Inhibition::Receiver,
        ] {
            let gate = OutputGate::new(Ownership::Hold);
            let fake = Fake::default();
            let policy = DesktopPolicy {
                inhibition,
                ..Default::default()
            };
            let mut desk = Desktop::new(gate.clone(), policy, fake.clone()).unwrap();
            let lifetime = usize::from(inhibition == Inhibition::Receiver);
            let music = claim(&gate, Route::Music);
            desk.begin(&music.generation()).unwrap();
            assert!(
                desk.present(&music.generation(), |_| panic!("music drew a picture"))
                    .is_err()
            );
            assert_eq!(fake.leases.get(), lifetime);
            drop(music);
            let video = claim(&gate, Route::Mirror);
            let generation = video.generation();
            desk.begin(&generation).unwrap();
            desk.present(&generation, |_| Ok(())).unwrap();
            assert_eq!(
                fake.leases.get(),
                usize::from(inhibition != Inhibition::Disabled)
            );
            assert!(
                desk.present(&generation, |_| Err(io::ErrorKind::BrokenPipe.into()))
                    .is_err()
            );
            assert_eq!(fake.surfaces.get(), 0);
            assert_eq!(fake.leases.get(), lifetime);
            drop(desk);
            assert_eq!(fake.leases.get(), 0);
        }
    }

    #[test]
    fn failed_open_clear_or_inhibition_rolls_back() {
        let gate = OutputGate::new(Ownership::Hold);
        let video = claim(&gate, Route::Direct);
        let generation = video.generation();
        for (fail_open, fail_clear, unavailable) in [
            (true, false, false),
            (false, true, false),
            (false, false, true),
        ] {
            let fake = Fake {
                fail_open,
                fail_clear,
                unavailable,
                ..Default::default()
            };
            let policy = DesktopPolicy {
                retain: true,
                inhibition: Inhibition::Video,
                ..Default::default()
            };
            let mut desk = Desktop::new(gate.clone(), policy, fake.clone()).unwrap();
            desk.begin(&generation).unwrap();
            let result = desk.present(&generation, |_| Ok(()));
            if fail_clear {
                result.unwrap();
                assert!(desk.stop(&generation, Stop::Normal).is_err());
            } else {
                assert!(result.is_err());
            }
            if unavailable {
                let policy = DesktopPolicy {
                    inhibition: Inhibition::Receiver,
                    ..policy
                };
                assert!(
                    matches!(Desktop::new(gate.clone(),policy,fake.clone()),Err(e) if e.kind()==io::ErrorKind::Unsupported)
                );
            }
            assert_eq!((fake.surfaces.get(), fake.leases.get()), (0, 0));
        }
    }
}
