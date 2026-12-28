//! Typed receiver policies. No argument, environment or filesystem search.
mod admission;
#[cfg(unix)]
mod beacon;
mod identity;
mod ports;
mod publication;

pub use admission::{Admission, Challenge, Connection};
#[cfg(unix)]
pub use beacon::Beacon;
pub use identity::{Device, DeviceId, Identity, IdentityPolicy};
pub use ports::{Bindings, Endpoint, Ports, Role, Transport};
pub use publication::{Active, Discovery, Registrar, Resolved, Service, Settings};

/// Closed error classes. Never carry host, provider or sender text.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum Error {
    Identity,
    Ports,
    Bind,
    Beacon,
    Discovery,
    Collision,
    Denied,
    Expired,
    Filter,
    Password,
    Pin,
}
