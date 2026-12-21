use std::{io, time::Duration};

use super::State;

/// Commands are the only lifecycle inputs a control adapter may submit.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Command {
    Authorize,
    Start,
    Pause,
    Resume,
    Flush,
    Stop,
    Eof,
}

/// Policy and cleanup events stay private to the owner.
#[derive(Clone, Copy, Debug)]
pub(super) enum Event<'a> {
    Control(Command),
    Granted(Duration),
    Denied,
    TimedOut,
    Expired,
    Completed(&'a [u8]),
    Cleaned,
}

/// Output requests, not acknowledgments of playback. Reset supersedes all
/// pending effects and specifies the desired state of the new generation.
#[derive(Debug, PartialEq, Eq)]
pub enum Effect {
    Start,
    Pause,
    Resume,
    Reset(State),
    Completed(Box<[u8]>),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Phase {
    CancelReaders,
    UnblockWrites,
    StopOutput,
    JoinWorkers,
}

/// Cleanup for resources owned by one connection. Missing resources (e.g.
/// output before a grant) must be a no-op, never allocated during cleanup.
pub trait Shutdown {
    fn run(&mut self, phase: Phase) -> io::Result<()>;
}
