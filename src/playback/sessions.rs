//! Single-threaded M3 owner for the clear fixture controller. No daemon routes.
use super::{
    Completion, Error, FetchError, Output, PlaybackController, PlaylistStore, Rate, RequestId,
    SegmentSource, Snapshot,
};
use crate::{
    auth::Provider,
    session::{self, Command, ConnectionId, Phase, Registry, SessionId, Shutdown, State, Ticket},
};
use std::{
    cell::{RefCell, RefMut},
    io,
    rc::Rc,
    time::Duration,
};

#[derive(Debug)]
pub enum SessionError {
    Lifecycle(session::Error),
    Playback(Error),
}

impl From<session::Error> for SessionError {
    fn from(error: session::Error) -> Self {
        Self::Lifecycle(error)
    }
}

impl From<Error> for SessionError {
    fn from(error: Error) -> Self {
        Self::Playback(error)
    }
}

// Only the serialized owner and its M3 shutdown hook can access the slot.
// Closing takes the controller out, even if callers retain a stale handle.
type Slot<S, O> = Rc<RefCell<Option<PlaybackController<S, O>>>>;

pub struct PlaybackSession<S: SegmentSource, O: Output> {
    id: SessionId,
    slot: Slot<S, O>,
}

struct Cleanup<S: SegmentSource, O: Output>(Slot<S, O>);

impl<S: SegmentSource, O: Output> Shutdown for Cleanup<S, O> {
    fn run(&mut self, phase: Phase) -> io::Result<()> {
        match phase {
            Phase::CancelReaders => {
                if let Some(player) = self.0.borrow_mut().as_mut() {
                    player.cancel();
                }
            }
            Phase::StopOutput => {
                if let Some(mut player) = self.0.take() {
                    player
                        .stop()
                        .map_err(|_| io::Error::other("HLS output rejected stop"))?;
                }
            }
            // The synchronous fixture adapter has no writers or workers.
            Phase::UnblockWrites | Phase::JoinWorkers => {}
        }
        Ok(())
    }
}

/// Drive `advance_to` before dispatching events and on idle ticks. Registry
/// owns authorization, expiry, identity, generations and ordered cleanup.
pub struct PlaybackSessions<P: Provider, S: SegmentSource, O: Output> {
    registry: Registry<P, Cleanup<S, O>>,
}

impl<P: Provider, S: SegmentSource, O: Output> PlaybackSessions<P, S, O> {
    pub fn new(limit: usize, auth_timeout: Duration) -> Self {
        Self {
            registry: Registry::new(limit, auth_timeout),
        }
    }

    pub fn connect(
        &mut self,
        connection: ConnectionId,
        provider: P,
    ) -> Result<PlaybackSession<S, O>, session::Error> {
        let slot = Rc::default();
        let id = self
            .registry
            .connect(connection, provider, Cleanup(Rc::clone(&slot)))?;
        self.registry.step(&id, Command::Authorize)?;
        Ok(PlaybackSession { id, slot })
    }

    pub fn advance_to(&mut self, now: Duration) -> Result<(), session::Error> {
        self.registry.advance_to(now)
    }

    pub fn state(&self, owner: &PlaybackSession<S, O>) -> Option<State> {
        self.registry.state(&owner.id)
    }

    // This adapter is the only effect consumer. Drain each synchronous
    // command immediately, so no effect can outlive its generation.
    fn transition(
        &mut self,
        owner: &PlaybackSession<S, O>,
        command: Command,
    ) -> Result<Ticket, session::Error> {
        self.registry.step(&owner.id, command)?;
        self.registry
            .pop_effect(&owner.id)
            .map(|(ticket, _)| ticket)
            .ok_or(session::Error::InvalidTransition)
    }

    /// Construct output only after M3 grants authorization and accepts Start.
    pub fn start(
        &mut self,
        owner: &PlaybackSession<S, O>,
        build: impl FnOnce() -> PlaybackController<S, O>,
    ) -> Result<(), session::Error> {
        self.transition(owner, Command::Start)?;
        owner.slot.replace(Some(build()));
        Ok(())
    }

    fn player<'a>(
        &self,
        owner: &'a PlaybackSession<S, O>,
    ) -> Result<RefMut<'a, PlaybackController<S, O>>, session::Error> {
        if self.state(owner).is_none() {
            return Err(session::Error::UnknownSession);
        }
        RefMut::filter_map(owner.slot.borrow_mut(), Option::as_mut)
            .map_err(|_| session::Error::InvalidTransition)
    }

    pub fn snapshot(&self, owner: &PlaybackSession<S, O>) -> Result<Snapshot, session::Error> {
        Ok(self.player(owner)?.snapshot())
    }

    pub fn select_language(
        &mut self,
        owner: &PlaybackSession<S, O>,
        language: &str,
    ) -> Result<(), SessionError> {
        Ok(self.player(owner)?.select_language(language)?)
    }

    pub fn replace(
        &mut self,
        owner: &PlaybackSession<S, O>,
        store: PlaylistStore,
    ) -> Result<(), SessionError> {
        Ok(self.player(owner)?.replace(store)?)
    }

    /// Pair the returned ticket with this seek's source events, including retries.
    pub fn seek(
        &mut self,
        owner: &PlaybackSession<S, O>,
        position: Duration,
    ) -> Result<Ticket, SessionError> {
        if self.state(owner) != Some(State::Streaming) {
            return Err(session::Error::InvalidTransition.into());
        }
        let mut player = self.player(owner)?;
        let pending = player.prepare_seek(position)?;
        let ticket = self.transition(owner, Command::Flush)?;
        player.dispatch(pending);
        Ok(ticket)
    }

    pub fn complete(
        &mut self,
        owner: &PlaybackSession<S, O>,
        ticket: &Ticket,
        id: &RequestId,
        result: Result<&[u8], FetchError>,
    ) -> Result<Completion, SessionError> {
        if self.registry.ticket(&owner.id).as_ref() != Some(ticket) {
            return Ok(Completion::Stale);
        }
        Ok(self.player(owner)?.complete(id, result)?)
    }

    pub fn set_rate(
        &mut self,
        owner: &PlaybackSession<S, O>,
        rate: Rate,
    ) -> Result<(), SessionError> {
        let command = match (self.state(owner), rate) {
            (Some(State::Streaming), Rate::Paused) => Some(Command::Pause),
            (Some(State::Paused), Rate::Normal | Rate::Double) => Some(Command::Resume),
            (Some(State::Streaming | State::Paused), _) => None,
            _ => return Err(session::Error::InvalidTransition.into()),
        };
        let mut player = self.player(owner)?;
        player.set_rate(rate)?;
        if let Some(command) = command {
            if command == Command::Pause {
                player.cancel();
            }
            self.transition(owner, command)?;
        }
        Ok(())
    }

    pub fn stop(&mut self, owner: &PlaybackSession<S, O>) -> Result<(), session::Error> {
        self.registry.step(&owner.id, Command::Stop)
    }

    pub fn shutdown(&mut self) -> Result<(), session::Error> {
        self.registry.shutdown()
    }
}
