use std::{collections::BTreeMap, sync::Arc, time::Duration};

use super::{Command, Effect, Error, Event, Provider, Session, Shutdown, State};

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct ConnectionId(pub u64);

/// A handle retains only the connection key, not the session or its buffers.
/// Allocation identity distinguishes reconnects even across registry restarts.
#[derive(Clone, Debug)]
pub struct SessionId(Arc<ConnectionId>);

impl PartialEq for SessionId {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

impl Eq for SessionId {}

/// Capture when dispatching work, never when receiving its completion.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Ticket {
    session: SessionId,
    pub(super) generation: u64,
}

/// A single owner serializes commands, policy checks, and teardown. No
/// registry lock is held while calling a provider or shutdown adapter.
pub struct Registry<P: Provider, S: Shutdown> {
    sessions: BTreeMap<ConnectionId, Session<P, S>>,
    limit: usize,
    now: Duration,
    auth_timeout: Duration,
    late_drops: u64,
}

impl<P: Provider, S: Shutdown> Registry<P, S> {
    pub fn new(limit: usize, auth_timeout: Duration) -> Self {
        Self {
            sessions: BTreeMap::new(),
            limit,
            now: Duration::ZERO,
            auth_timeout,
            late_drops: 0,
        }
    }

    pub fn connect(
        &mut self,
        connection: ConnectionId,
        provider: P,
        shutdown: S,
    ) -> Result<SessionId, Error> {
        if self.sessions.contains_key(&connection) {
            return Err(Error::DuplicateConnection);
        }
        if self.sessions.len() == self.limit {
            return Err(Error::RegistryFull);
        }
        let id = SessionId(Arc::new(connection));
        self.sessions.insert(
            connection,
            Session {
                ticket: Ticket {
                    session: id.clone(),
                    generation: 0,
                },
                state: State::Connected,
                provider,
                deadline: Duration::ZERO,
                effects: Default::default(),
                queued_bytes: 0,
                shutdown,
            },
        );
        Ok(id)
    }

    fn get(&self, id: &SessionId) -> Option<&Session<P, S>> {
        self.sessions
            .get(id.0.as_ref())
            .filter(|s| &s.ticket.session == id)
    }

    fn get_mut(&mut self, id: &SessionId) -> Option<&mut Session<P, S>> {
        self.sessions
            .get_mut(id.0.as_ref())
            .filter(|s| &s.ticket.session == id)
    }

    /// Absolute grant expiry on the same monotonic timeline as advance_to.
    pub fn grant_deadline(&self, id: &SessionId) -> Option<Duration> {
        self.get(id)
            .filter(|s| matches!(s.state, State::Ready | State::Streaming | State::Paused))
            .map(|s| s.deadline)
    }

    pub fn state(&self, id: &SessionId) -> Option<State> {
        self.get(id).map(|s| s.state)
    }

    pub fn step(&mut self, id: &SessionId, command: Command) -> Result<(), Error> {
        let deadline = self.now.saturating_add(self.auth_timeout);
        let Some(session) = self.get_mut(id) else {
            return match command {
                Command::Stop | Command::Eof => Ok(()),
                _ => Err(Error::UnknownSession),
            };
        };
        let result = session.step(Event::Control(command));
        if command == Command::Authorize && result.is_ok() {
            session.deadline = deadline;
        }
        if session.state == State::Closed {
            self.sessions.remove(id.0.as_ref());
        }
        result
    }

    /// Drive policy and expiry on every clock tick, including while idle.
    /// Deadlines are exclusive: a result at the timeout is already too late.
    pub fn advance_to(&mut self, now: Duration) -> Result<(), Error> {
        if now < self.now {
            return Err(Error::TimeReversed);
        }
        self.now = now;
        self.visit_all(|session| session.tick(now))
    }

    pub fn ticket(&self, id: &SessionId) -> Option<Ticket> {
        self.get(id)
            .filter(|s| s.state == State::Streaming)
            .map(|s| s.ticket.clone())
    }

    pub fn complete(&mut self, ticket: &Ticket, payload: &[u8]) -> Result<(), Error> {
        let Some(session) = self
            .get_mut(&ticket.session)
            .filter(|s| &s.ticket == ticket)
        else {
            self.late_drops = self.late_drops.saturating_add(1);
            return Ok(());
        };
        session.step(Event::Completed(payload))
    }

    pub fn late_drops(&self) -> u64 {
        self.late_drops
    }

    pub fn pop_effect(&mut self, id: &SessionId) -> Option<(Ticket, Effect)> {
        let session = self.get_mut(id)?;
        let effect = session.pop()?;
        Some((session.ticket.clone(), effect))
    }

    fn visit_all(
        &mut self,
        mut visit: impl FnMut(&mut Session<P, S>) -> Result<(), Error>,
    ) -> Result<(), Error> {
        let mut first_error = None;
        self.sessions.retain(|_, session| {
            if let Err(error) = visit(session) {
                first_error.get_or_insert(error);
            }
            session.state != State::Closed
        });
        first_error.map_or(Ok(()), Err)
    }

    /// Stop every current owner and report the first failure after cleanup.
    pub fn shutdown(&mut self) -> Result<(), Error> {
        self.visit_all(|session| session.step(Event::Control(Command::Stop)))
    }
}

impl<P: Provider, S: Shutdown> Drop for Registry<P, S> {
    fn drop(&mut self) {
        let _ = self.shutdown();
    }
}
