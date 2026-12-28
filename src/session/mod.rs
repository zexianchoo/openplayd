//! Connection lifecycle model. Used by clear ingress, never by the default probe.
pub mod desktop;
mod events;
pub mod feedback;
pub mod ownership;
mod registry;
mod state;

pub use events::{Command, Effect, Phase, Shutdown};
pub use registry::{ConnectionId, Registry, SessionId, Ticket};
pub use state::State;

use crate::auth::{Decision, Provider};
use events::Event;
use std::{collections::VecDeque, io, task::Poll, time::Duration};

/// Per-session limits on pending effects and their owned payload bytes.
pub const MAX_EFFECTS: usize = 16;
pub const MAX_BYTES: usize = 16 * 1024;

#[derive(Debug)]
pub enum Error {
    DuplicateConnection,
    RegistryFull,
    UnknownSession,
    CounterExhausted,
    TimeReversed,
    InvalidTransition,
    QueueFull,
    Shutdown(io::Error),
}

struct Session<P, S> {
    ticket: Ticket,
    state: State,
    provider: P,
    deadline: Duration,
    effects: VecDeque<Effect>,
    queued_bytes: usize,
    shutdown: S,
}

impl<P: Provider, S: Shutdown> Session<P, S> {
    fn tick(&mut self, now: Duration) -> Result<(), Error> {
        let event = match self.state {
            State::Authorizing if now >= self.deadline => Event::TimedOut,
            State::Authorizing => match self.provider.poll(now) {
                Poll::Pending => return Ok(()),
                Poll::Ready(Decision::Granted { expires_at }) if expires_at > now => {
                    Event::Granted(expires_at)
                }
                Poll::Ready(_) => Event::Denied,
            },
            State::Ready | State::Streaming | State::Paused
                if now >= self.deadline || self.provider.revoked() =>
            {
                Event::Expired
            }
            _ => return Ok(()),
        };
        self.step(event)
    }

    fn step(&mut self, event: Event<'_>) -> Result<(), Error> {
        use Command::*;
        let next = self.state.next(event).ok_or(Error::InvalidTransition)?;
        // Do not commit a transition when its effect cannot be queued.
        match event {
            Event::Granted(expiry) => self.deadline = expiry,
            Event::Control(Start) => self.enqueue(Effect::Start)?,
            Event::Control(Pause) => self.enqueue(Effect::Pause)?,
            Event::Control(Resume) => self.enqueue(Effect::Resume)?,
            Event::Control(Flush) => {
                self.ticket.generation = self
                    .ticket
                    .generation
                    .checked_add(1)
                    .ok_or(Error::CounterExhausted)?;
                self.effects.clear();
                self.queued_bytes = 0;
                self.effects.push_back(Effect::Reset(next));
            }
            Event::Completed(bytes) => {
                if bytes.len() > MAX_BYTES - self.queued_bytes || self.effects.len() == MAX_EFFECTS
                {
                    return Err(Error::QueueFull);
                }
                self.effects.push_back(Effect::Completed(bytes.into()));
                self.queued_bytes += bytes.len();
            }
            _ => {}
        }
        self.state = next;
        if next == State::Closing {
            self.close()?;
        }
        Ok(())
    }

    fn enqueue(&mut self, effect: Effect) -> Result<(), Error> {
        if self.effects.len() == MAX_EFFECTS {
            return Err(Error::QueueFull);
        }
        self.effects.push_back(effect);
        Ok(())
    }

    fn pop(&mut self) -> Option<Effect> {
        let effect = self.effects.pop_front()?;
        if let Effect::Completed(bytes) = &effect {
            self.queued_bytes -= bytes.len();
        }
        Some(effect)
    }

    fn close(&mut self) -> Result<(), Error> {
        use Phase::*;
        self.effects.clear();
        self.queued_bytes = 0;
        // Cancellation never competes for queue space. Attempt every phase
        // even when an earlier operation fails, preserving the first error.
        let mut result = Ok(());
        for phase in [CancelReaders, UnblockWrites, StopOutput, JoinWorkers] {
            result = result.and(self.shutdown.run(phase));
        }
        self.state = self
            .state
            .next(Event::Cleaned)
            .ok_or(Error::InvalidTransition)?;
        result.map_err(Error::Shutdown)
    }
}

pub mod av;
