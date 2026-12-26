//! Plays videos that a paired sender names by URL.
mod fetch;
mod playlist;
mod relay;
mod source;
mod target;
#[cfg(test)]
mod testing;

pub use target::Policy;

/// Why a video could not play. Carries nothing from the sender or the network.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reason {
    /// The address, redirect or link is not allowed.
    Denied = 1,
    /// The source did not answer, or refused.
    Unavailable,
    /// Live, not seekable, or a format this receiver does not play.
    Unsupported,
    Protected,
    TooLarge,
    /// Nothing new could be shown for too long.
    Stalled,
    Decoder,
    Output,
}
