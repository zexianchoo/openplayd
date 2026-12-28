//! Serialize native output admission, not pairing or format negotiation. The
//! control reader owns the lease until its last output has been stopped. Closing
//! that reader requests cancellation. Lease drop acknowledges teardown.
use super::feedback::{Feedback, FeedbackTimeout};
use std::{
    net::{Shutdown, TcpStream},
    sync::{Arc, Condvar, Mutex, MutexGuard},
    time::{Duration, Instant},
};

const RELEASE_LIMIT: Duration = Duration::from_secs(2);

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Ownership {
    #[default]
    Hold,
    Takeover,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Route {
    Direct,
    Mirror,
    Music,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Refusal {
    Busy,
    Expired,
    Cleanup,
    Unavailable,
}

/// Allocation identity prevents reuse even after restarting a receiver.
#[derive(Clone, Debug)]
pub struct Generation(Arc<()>);

impl PartialEq for Generation {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}
impl Eq for Generation {}

struct Active {
    generation: Generation,
    route: Route,
    control: TcpStream,
    retiring: bool,
    feedback: Feedback,
}

#[derive(Default)]
struct State {
    active: Option<Active>,
    failed: bool,
}

struct Shared {
    policy: Ownership,
    timeout: FeedbackTimeout,
    state: Mutex<State>,
    changed: Condvar,
    admission: Mutex<()>,
}

/// Clone the same gate for all routes on one receiver, never per connection.
#[derive(Clone)]
pub struct OutputGate(Arc<Shared>);

/// Declare this after the resources it guards. On cleanup failure call
/// [`Self::failed`] before releasing the lease so the gate stays closed.
pub struct OutputLease {
    gate: OutputGate,
    generation: Generation,
}

impl OutputGate {
    pub fn new(policy: Ownership) -> Self {
        Self::with_timeout(policy, FeedbackTimeout::DISABLED)
    }

    pub fn with_timeout(policy: Ownership, timeout: FeedbackTimeout) -> Self {
        Self(Arc::new(Shared {
            policy,
            timeout,
            state: Mutex::default(),
            changed: Condvar::new(),
            admission: Mutex::new(()),
        }))
    }

    fn lock(&self) -> Result<MutexGuard<'_, State>, Refusal> {
        self.0.state.lock().map_err(|_| Refusal::Cleanup)
    }

    pub fn current(&self, generation: &Generation) -> bool {
        self.lock().is_ok_and(|state| {
            !state.failed
                && state
                    .active
                    .as_ref()
                    .is_some_and(|a| !a.retiring && a.generation == *generation)
        })
    }

    pub fn active(&self) -> Option<Route> {
        self.lock().ok()?.active.as_ref().map(|a| a.route)
    }

    pub fn timeout(&self) -> FeedbackTimeout {
        self.0.timeout
    }

    /// Poll only the authenticated control stream holding the output lease.
    /// On expiry return to the connection's ordinary EOF/teardown path.
    pub fn feedback_deadline(
        &self,
        control: &TcpStream,
        now: Instant,
        received: bool,
    ) -> Result<Option<Instant>, Refusal> {
        if self.timeout() == FeedbackTimeout::DISABLED {
            return Ok(None);
        }
        let mut state = self.lock()?;
        let Some(active) = state.active.as_mut() else {
            return Ok(None);
        };
        if !same_connection(&active.control, control) {
            return Ok(None);
        }
        if active.retiring || active.feedback.expire(&active.generation, now) {
            active.retiring = true;
            return Err(Refusal::Expired);
        }
        if received {
            active.feedback.refresh(&active.generation, now);
        }
        Ok(active.feedback.deadline())
    }

    pub fn policy(&self) -> Ownership {
        self.0.policy
    }

    /// Call only after authorization and complete format validation, immediately
    /// before opening outputs. Concurrent setup is refused, not queued for a
    /// second takeover. No lock needed for teardown is held while waiting.
    pub fn claim(
        &self,
        route: Route,
        control: &TcpStream,
        grant_deadline: Instant,
    ) -> Result<OutputLease, Refusal> {
        self.acquire(route, control, grant_deadline, None)
    }

    /// Compare-and-claim for a direct load, whose format probe may take time.
    /// A candidate prepared against one owner may not evict a newer one.
    pub(crate) fn snapshot(&self) -> Result<Option<Generation>, Refusal> {
        Ok(self.lock()?.active.as_ref().map(|a| a.generation.clone()))
    }

    pub(crate) fn acquire(
        &self,
        route: Route,
        control: &TcpStream,
        grant_deadline: Instant,
        expected: Option<Option<Generation>>,
    ) -> Result<OutputLease, Refusal> {
        self.acquire_at(route, control, grant_deadline, expected, Instant::now)
    }

    fn acquire_at(
        &self,
        route: Route,
        control: &TcpStream,
        grant_deadline: Instant,
        expected: Option<Option<Generation>>,
        now: impl Fn() -> Instant,
    ) -> Result<OutputLease, Refusal> {
        let _admission = self.0.admission.try_lock().map_err(|_| Refusal::Busy)?;
        let control = control.try_clone().map_err(|_| Refusal::Unavailable)?;
        let mut state = self.lock()?;
        if state.failed {
            return Err(Refusal::Cleanup);
        }
        let admitted = now();
        if admitted >= grant_deadline {
            return Err(Refusal::Expired);
        }
        if let Some(expected) = expected
            && expected.as_ref() != state.active.as_ref().map(|a| &a.generation)
        {
            return Err(Refusal::Busy);
        }
        if let Some(old) = &mut state.active {
            if self.policy() == Ownership::Hold
                || old.retiring
                || same_connection(&old.control, &control)
            {
                return Err(Refusal::Busy);
            }
            old.retiring = true;
            if old.control.shutdown(Shutdown::Both).is_err() {
                return Err(Refusal::Cleanup);
            }
            let limit = RELEASE_LIMIT.min(grant_deadline.saturating_duration_since(admitted));
            state = self
                .0
                .changed
                .wait_timeout_while(state, limit, |s| s.active.is_some() && !s.failed)
                .map_err(|_| Refusal::Cleanup)?
                .0;
            if state.active.is_some() || state.failed {
                return Err(Refusal::Cleanup);
            }
            if now() >= grant_deadline {
                return Err(Refusal::Expired);
            }
        }
        let generation = Generation(Arc::new(()));
        state.active = Some(Active {
            generation: generation.clone(),
            route,
            control,
            retiring: false,
            feedback: self.timeout().start(generation.clone(), Instant::now()),
        });
        Ok(OutputLease {
            gate: self.clone(),
            generation,
        })
    }
}

fn same_connection(a: &TcpStream, b: &TcpStream) -> bool {
    matches!((a.peer_addr(),b.peer_addr()), (Ok(x),Ok(y)) if x==y)
        && matches!((a.local_addr(),b.local_addr()), (Ok(x),Ok(y)) if x==y)
}

impl OutputLease {
    pub fn generation(&self) -> Generation {
        self.generation.clone()
    }
    pub fn is_current(&self) -> bool {
        self.gate.current(&self.generation)
    }

    /// Rebind a continuing sender's replacement clip to the connection which
    /// started it. The previous clip's callbacks immediately become stale.
    pub fn replace(&mut self, control: &TcpStream, grant_deadline: Instant) -> Result<(), Refusal> {
        let control = control.try_clone().map_err(|_| Refusal::Unavailable)?;
        let mut state = self.gate.lock()?;
        if state.failed {
            return Err(Refusal::Cleanup);
        }
        if Instant::now() >= grant_deadline {
            return Err(Refusal::Expired);
        }
        let active = state
            .active
            .as_mut()
            .filter(|a| a.generation == self.generation && !a.retiring)
            .ok_or(Refusal::Busy)?;
        self.generation = Generation(Arc::new(()));
        active.generation = self.generation.clone();
        active.control = control;
        active.feedback = self
            .gate
            .timeout()
            .start(self.generation.clone(), Instant::now());
        Ok(())
    }

    pub fn failed(&self) {
        if let Ok(mut state) = self.gate.lock() {
            state.failed = true;
            self.gate.0.changed.notify_all();
        }
    }
}

impl Drop for OutputLease {
    fn drop(&mut self) {
        if let Ok(mut state) = self.gate.lock() {
            state.active.take_if(|a| a.generation == self.generation);
            self.gate.0.changed.notify_all();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{io::Read, net::TcpListener, thread};

    fn pair() -> (TcpStream, TcpStream) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let peer = TcpStream::connect(listener.local_addr().unwrap()).unwrap();
        let reader = listener.accept().unwrap().0;
        // Observe the FIN at the sender. A read already blocked on the
        // receiver can time out on Windows after shutdown on a clone.
        peer.set_read_timeout(Some(RELEASE_LIMIT)).unwrap();
        (reader, peer)
    }

    #[test]
    fn hold_and_failed_cleanup_never_open_a_second_output() {
        let gate = OutputGate::new(Ownership::Hold);
        let (a, _a) = pair();
        let (b, _b) = pair();
        let grant = Instant::now() + Duration::from_secs(10);
        let mut lease = gate.claim(Route::Music, &a, grant).unwrap();
        let old = lease.generation();
        assert_eq!(
            gate.claim(Route::Mirror, &b, grant).err(),
            Some(Refusal::Busy)
        );
        assert!(gate.current(&old));
        lease.replace(&a, grant).unwrap();
        assert!(!gate.current(&old));
        assert!(lease.is_current());
        drop(lease);
        let lease = gate.claim(Route::Direct, &b, grant).unwrap();
        lease.failed();
        drop(lease);
        assert_eq!(
            gate.claim(Route::Mirror, &a, grant).err(),
            Some(Refusal::Cleanup)
        );
    }

    #[test]
    fn foreign_feedback_and_a_stale_wakeup_cannot_reset_the_replacement() {
        let gate = OutputGate::with_timeout(Ownership::Hold, FeedbackTimeout(1));
        let (a, _a) = pair();
        let (b, _b) = pair();
        let grant = Instant::now() + Duration::from_secs(15);
        let mut lease = gate.claim(Route::Mirror, &a, grant).unwrap();
        let first = gate
            .feedback_deadline(&a, Instant::now(), false)
            .unwrap()
            .unwrap();
        let just_before = first - Duration::from_millis(1);
        assert_eq!(gate.feedback_deadline(&b, just_before, true), Ok(None));
        assert_eq!(
            gate.feedback_deadline(&a, just_before, false),
            Ok(Some(first))
        );
        let due = gate
            .feedback_deadline(&a, just_before, true)
            .unwrap()
            .unwrap();
        assert!(due > first);
        assert_eq!(gate.feedback_deadline(&a, first, false), Ok(Some(due)));
        lease.replace(&b, grant).unwrap();
        assert_eq!(gate.feedback_deadline(&a, due, false), Ok(None));
        assert!(lease.is_current());
        let final_deadline = gate
            .feedback_deadline(&b, Instant::now(), false)
            .unwrap()
            .unwrap();
        assert_eq!(
            gate.feedback_deadline(&b, final_deadline, true),
            Err(Refusal::Expired)
        );
        assert!(!lease.is_current());
        drop(lease);
        assert!(gate.claim(Route::Direct, &a, grant).is_ok());
    }

    #[test]
    fn a_grant_expiring_during_cleanup_cannot_start_the_candidate() {
        use std::sync::atomic::{AtomicBool, Ordering};
        let gate = OutputGate::new(Ownership::Takeover);
        let (a, mut peer) = pair();
        let (b, _b) = pair();
        let start = Instant::now();
        let grant = start + Duration::from_secs(10);
        let lease = gate.claim(Route::Mirror, &a, grant).unwrap();
        let expired = Arc::new(AtomicBool::new(false));
        let clock = expired.clone();
        let worker = thread::spawn(move || {
            assert_eq!(peer.read(&mut [0]).unwrap(), 0);
            clock.store(true, Ordering::SeqCst);
            drop(lease);
        });
        let result = gate.acquire_at(Route::Direct, &b, grant, None, || {
            if expired.load(Ordering::SeqCst) {
                grant
            } else {
                start
            }
        });
        worker.join().unwrap();
        assert_eq!(result.err(), Some(Refusal::Expired));
        assert_eq!(gate.active(), None);
    }

    #[test]
    fn takeover_waits_for_release_and_rejects_stale_contenders() {
        let gate = OutputGate::new(Ownership::Takeover);
        let (a, mut peer) = pair();
        let (b, _b) = pair();
        let (c, _c) = pair();
        let grant = Instant::now() + Duration::from_secs(10);
        let lease = gate.claim(Route::Mirror, &a, grant).unwrap();
        let old = gate.snapshot().unwrap();
        assert_eq!(
            gate.claim(Route::Direct, &b, Instant::now()).err(),
            Some(Refusal::Expired)
        );
        assert!(lease.is_current());
        let contender = gate.clone();
        let worker = thread::spawn(move || contender.claim(Route::Music, &b, grant));
        assert_eq!(peer.read(&mut [0]).unwrap(), 0);
        assert!(!lease.is_current());
        assert!(!worker.is_finished());
        assert_eq!(
            gate.claim(Route::Direct, &c, grant).err(),
            Some(Refusal::Busy)
        );
        drop(lease);
        let next = worker.join().unwrap().unwrap();
        assert_eq!(
            gate.acquire(Route::Direct, &c, grant, Some(old)).err(),
            Some(Refusal::Busy)
        );
        assert!(next.is_current());
        drop(next);
        assert_eq!(gate.active(), None);
    }
}
