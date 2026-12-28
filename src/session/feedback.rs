//! A feedback deadline is scoped to one output generation, never the source
//! or a decoder. Feed only authenticated control feedback from its owner.
use super::ownership::Generation;
use std::time::{Duration, Instant};

/// Compatibility setting: 15 seconds. Zero disables this timer alone.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FeedbackTimeout(pub u32);

impl Default for FeedbackTimeout {
    fn default() -> Self {
        Self(15)
    }
}

impl FeedbackTimeout {
    pub const DISABLED: Self = Self(0);

    pub fn start(self, generation: Generation, now: Instant) -> Feedback {
        Feedback {
            timeout: self,
            generation,
            last: now,
            expired: false,
        }
    }
}

/// Only the current owner can renew its timer. Old scheduled wakeups recheck
/// the actual last feedback and generation, not the time they were queued.
pub struct Feedback {
    timeout: FeedbackTimeout,
    generation: Generation,
    last: Instant,
    expired: bool,
}

impl Feedback {
    pub fn deadline(&self) -> Option<Instant> {
        if self.expired || self.timeout.0 == 0 {
            return None;
        }
        self.last
            .checked_add(Duration::from_secs(self.timeout.0.into()))
    }

    /// Never revive an expired session, even exactly on the deadline.
    pub fn refresh(&mut self, owner: &Generation, now: Instant) -> bool {
        if self.generation != *owner
            || self.expired
            || now < self.last
            || self.deadline().is_some_and(|when| now >= when)
        {
            return false;
        }
        self.last = now;
        true
    }

    /// Returns true exactly once, for the matching generation only.
    pub fn expire(&mut self, owner: &Generation, now: Instant) -> bool {
        if self.generation == *owner && self.deadline().is_some_and(|when| now >= when) {
            self.expired = true;
            return true;
        }
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::session::ownership::{OutputGate, Ownership, Route};
    use std::net::{TcpListener, TcpStream};

    #[test]
    fn only_timely_owner_feedback_moves_expiry() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let _client = TcpStream::connect(listener.local_addr().unwrap()).unwrap();
        let socket = listener.accept().unwrap().0;
        let gate = OutputGate::new(Ownership::Hold);
        let start = Instant::now();
        let grant = start + Duration::from_secs(60);
        let mut lease = gate.claim(Route::Direct, &socket, grant).unwrap();
        let stale = lease.generation();
        lease.replace(&socket, grant).unwrap();
        let current = lease.generation();
        assert_eq!(FeedbackTimeout::default(), FeedbackTimeout(15));
        for secs in [1, 15] {
            let mut timer = FeedbackTimeout(secs).start(current.clone(), start);
            let first = start + Duration::from_secs(secs.into());
            let just_before = first - Duration::from_millis(1);
            assert!(!timer.expire(&current, just_before));
            assert!(!timer.refresh(&stale, just_before));
            assert_eq!(timer.deadline(), Some(first));
            assert!(timer.refresh(&current, just_before));
            assert!(!timer.expire(&current, first));
            let due = timer.deadline().unwrap();
            assert!(!timer.expire(&stale, due));
            assert!(!timer.refresh(&current, due));
            assert!(timer.expire(&current, due));
            assert!(!timer.expire(&current, due + Duration::from_secs(1)));
            assert!(!timer.refresh(&current, due));
        }
        let mut disabled = FeedbackTimeout::DISABLED.start(current.clone(), start);
        assert_eq!(disabled.deadline(), None);
        assert!(!disabled.expire(&current, grant));
        drop(lease);
        assert!(!gate.current(&current));
    }
}
