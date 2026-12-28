//! Per-session policy boundary. No provider is installed by the daemon.
use std::{task::Poll, time::Duration};

#[cfg(feature = "mirroring")]
pub mod fairplay;
#[cfg(feature = "pairing")]
pub mod native;
#[cfg(feature = "pairing")]
pub mod trust;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Decision {
    Granted { expires_at: Duration },
    Denied,
}

/// One nonblocking authorization attempt. Times are absolute offsets from
/// the registry's monotonic origin. Pending attempts may be dropped on close.
pub trait Provider {
    fn poll(&mut self, now: Duration) -> Poll<Decision>;

    /// Nonblocking withdrawal of an already-issued grant.
    fn revoked(&self) -> bool {
        false
    }
}
