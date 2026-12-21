use super::{Error, PlaylistStore};
use std::{sync::Arc, time::Duration};

pub const MAX_SEGMENT_BYTES: usize = 1024 * 1024;
const MAX_ATTEMPTS: u8 = 3;

/// Opaque, single-attempt identity. A late event retains its allocation, so
/// neither retries nor independent session owners can reuse its identity.
#[derive(Clone, Debug)]
pub struct RequestId(Arc<()>);

impl PartialEq for RequestId {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}
impl Eq for RequestId {}

#[derive(Debug, PartialEq, Eq)]
pub enum FetchError {
    Missing,
    Timeout,
    TooLarge,
}

/// One outstanding local read. Start must return promptly and report the
/// result (including startup failure or timeout) via the owner's `complete`.
/// Report `TooLarge` instead of truncating at `MAX_SEGMENT_BYTES`. Only the
/// controller may initiate retries.
pub trait SegmentSource {
    fn start(&mut self, id: RequestId, uri: &str);
    /// Synchronous barrier: release the read and prevent further work for id.
    /// An already queued result may still reach the controller.
    fn cancel(&mut self, id: &RequestId);
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Rate {
    Paused,
    Normal,
    Double,
}

#[derive(Debug)]
pub enum Command<'a> {
    Seek {
        position: Duration,
        offset: Duration,
        segment: &'a [u8],
    },
    Rate(Rate),
    Stop,
}

#[derive(Debug)]
pub struct OutputError;

/// The local adapter must acknowledge application, not merely queue a command.
pub trait Output {
    fn apply(&mut self, command: Command<'_>) -> Result<(), OutputError>;
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Snapshot {
    pub position: Option<Duration>,
    pub rate: Rate,
    pub stopped: bool,
}

#[derive(Debug, PartialEq, Eq)]
pub enum Completion {
    Applied,
    Retrying,
    Stale,
}

pub(super) struct Pending {
    id: RequestId,
    uri: String,
    position: Duration,
    offset: Duration,
    attempt: u8,
}

/// One serialized owner per session. No independent timers or retry workers.
pub struct PlaybackController<S: SegmentSource, O: Output> {
    store: PlaylistStore,
    source: S,
    output: O,
    pending: Option<Pending>,
    acknowledged: Snapshot,
    closing: bool,
}

impl<S: SegmentSource, O: Output> PlaybackController<S, O> {
    pub fn new(store: PlaylistStore, source: S, output: O) -> Self {
        Self {
            store,
            source,
            output,
            pending: None,
            closing: false,
            acknowledged: Snapshot {
                position: None,
                rate: Rate::Paused,
                stopped: false,
            },
        }
    }

    pub fn snapshot(&self) -> Snapshot {
        self.acknowledged
    }

    pub fn language(&self) -> &str {
        self.store.language()
    }

    fn ensure_open(&self) -> Result<(), Error> {
        if self.closing {
            Err(Error::Stopped)
        } else {
            Ok(())
        }
    }

    pub fn select_language(&mut self, language: &str) -> Result<(), Error> {
        self.ensure_open()?;
        if !self.language().eq_ignore_ascii_case(language) {
            self.store.select(language)?;
            self.cancel();
        }
        Ok(())
    }

    /// Missing selection rejects the replacement without disturbing active work.
    pub fn replace(&mut self, mut store: PlaylistStore) -> Result<(), Error> {
        self.ensure_open()?;
        store.select(self.language())?;
        self.cancel();
        self.store = store;
        Ok(())
    }

    pub fn cancel(&mut self) {
        if let Some(pending) = self.pending.take() {
            self.source.cancel(&pending.id);
        }
    }

    /// Success means the read started, not that output has moved. Only
    /// `complete` returning `Applied` acknowledges this position.
    pub fn seek(&mut self, position: Duration) -> Result<(), Error> {
        let pending = self.prepare_seek(position)?;
        self.dispatch(pending);
        Ok(())
    }

    pub(super) fn prepare_seek(&self, position: Duration) -> Result<Pending, Error> {
        self.ensure_open()?;
        let (uri, offset) = self.store.locate(position)?;
        Ok(Pending {
            id: RequestId(Arc::new(())),
            uri: uri.to_owned(),
            position,
            offset,
            attempt: 1,
        })
    }

    pub(super) fn dispatch(&mut self, pending: Pending) {
        self.cancel();
        self.source.start(pending.id.clone(), &pending.uri);
        self.pending = Some(pending);
    }

    pub fn complete(
        &mut self,
        id: &RequestId,
        result: Result<&[u8], FetchError>,
    ) -> Result<Completion, Error> {
        let Some(mut pending) = self.pending.take_if(|p| &p.id == id) else {
            return Ok(Completion::Stale);
        };
        let segment = match result {
            Ok(bytes) if (1..=MAX_SEGMENT_BYTES).contains(&bytes.len()) => bytes,
            Ok(_) | Err(FetchError::TooLarge) => return Err(Error::InvalidSegment),
            Err(error) if pending.attempt == MAX_ATTEMPTS => return Err(Error::Exhausted(error)),
            Err(_) => {
                pending.id = RequestId(Arc::new(()));
                pending.attempt += 1;
                self.dispatch(pending);
                return Ok(Completion::Retrying);
            }
        };
        self.output
            .apply(Command::Seek {
                position: pending.position,
                offset: pending.offset,
                segment,
            })
            .map_err(|_| Error::Output)?;
        self.acknowledged.position = Some(pending.position);
        Ok(Completion::Applied)
    }

    pub fn set_rate(&mut self, rate: Rate) -> Result<(), Error> {
        self.ensure_open()?;
        self.output
            .apply(Command::Rate(rate))
            .map_err(|_| Error::Output)?;
        self.acknowledged.rate = rate;
        Ok(())
    }

    /// Even when the output refuses stop, admission stays closed. Call stop
    /// again to retry that acknowledgement, never to restart segment reads.
    pub fn stop(&mut self) -> Result<(), Error> {
        if !self.acknowledged.stopped {
            self.closing = true;
            self.cancel();
            self.output
                .apply(Command::Stop)
                .map_err(|_| Error::Output)?;
            self.acknowledged.stopped = true;
            self.acknowledged.rate = Rate::Paused;
        }
        Ok(())
    }
}

impl<S: SegmentSource, O: Output> Drop for PlaybackController<S, O> {
    fn drop(&mut self) {
        // A refused stop may be retried explicitly, never by registry teardown.
        if !self.closing {
            let _ = self.stop();
        }
    }
}
