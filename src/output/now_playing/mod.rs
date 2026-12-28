//! Opt-in, inline artwork for standalone music. No media references or file I/O.
//! Allocate one [NowPlaying] per authorized music owner, never per request.
//! No selected display means no worker and no calls to this module.
mod parse;
mod terminal;
pub use parse::{Cover, MAX_IMAGE, MAX_METADATA, Metadata};
pub use terminal::Terminal;

use crate::session::SessionId;
use std::{
    io,
    sync::{Arc, Condvar, Mutex, MutexGuard},
    thread::{self, JoinHandle},
    time::Instant,
};

/// A trusted, session-local presentation target. Replace the entire display on
/// each call. Callbacks must be nonblocking and may not reenter the session.
/// Never interpret text as markup, fetch references or log the supplied data.
pub trait Sink: Send {
    fn present(&mut self, metadata: &Metadata, cover: Option<&Cover>);
    fn clear(&mut self);
}

/// A single decoder owns no output authority. A track and every cover use the
/// owner's increasing request order, with no counter that can wrap or reset.
pub struct NowPlaying {
    shared: Arc<Shared>,
    worker: Option<JoinHandle<()>>,
}

struct Shared {
    state: Mutex<State>,
    wake: Condvar,
}

struct State {
    owner: SessionId,
    expires: Instant,
    stopped: bool,
    sink: Box<dyn Sink>,
    track: Option<Track>,
    order: Option<u64>,
    pending: Option<Job>,
}

struct Track {
    generation: u64,
    timestamp: Option<u32>,
    metadata: Metadata,
}

struct Job {
    owner: SessionId,
    generation: u64,
    order: u64,
    mime: &'static str,
    bytes: Vec<u8>,
}

impl NowPlaying {
    /// Bind to the verified connection and its exclusive grant deadline. Use
    /// the registry's allocation identity, never a network or sender ID. Drop
    /// on revocation, disconnect, disable, stop or a switch to video.
    pub fn new(owner: &SessionId, expires: Instant, sink: impl Sink + 'static) -> io::Result<Self> {
        Self::with_decoder(owner, expires, sink, Cover::decode)
    }

    fn with_decoder(
        owner: &SessionId,
        expires: Instant,
        sink: impl Sink + 'static,
        decode: impl FnMut(&str, &[u8]) -> Option<Cover> + Send + 'static,
    ) -> io::Result<Self> {
        if Instant::now() >= expires {
            return Err(io::ErrorKind::PermissionDenied.into());
        }
        let shared = Arc::new(Shared {
            state: Mutex::new(State {
                owner: owner.clone(),
                expires,
                stopped: false,
                sink: Box::new(sink),
                track: None,
                order: None,
                pending: None,
            }),
            wake: Condvar::new(),
        });
        let decoder = shared.clone();
        let worker = thread::Builder::new().spawn(move || decoder.run(decode))?;
        Ok(Self {
            shared,
            worker: Some(worker),
        })
    }

    /// Process one authorized music SET_PARAMETER. True means accepted, not
    /// that an asynchronous decode succeeded. A rejection is local to artwork.
    /// The transport supplies validated CSeq as order and the raw RTP-Info.
    /// Without a track timestamp only text can be displayed safely.
    pub fn parameter(
        &mut self,
        owner: &SessionId,
        content_type: &str,
        rtp_info: Option<&str>,
        order: u64,
        body: &[u8],
    ) -> bool {
        let mut state = self.shared.lock();
        if !state.active() || owner != &state.owner || state.order.is_some_and(|n| order <= n) {
            return false;
        }
        let timestamp = match rtp_info {
            Some(info) => match rtptime(info) {
                Some(value) => Some(value),
                None => return false,
            },
            None => None,
        };
        if content_type.eq_ignore_ascii_case("application/x-dmap-tagged") {
            if let (Some(old), Some(new)) =
                (state.track.as_ref().and_then(|t| t.timestamp), timestamp)
                && new.wrapping_sub(old) >= 1 << 31
            {
                return false;
            }
            let metadata = if body.is_empty() {
                None
            } else {
                let Some(metadata) = Metadata::parse(body) else {
                    return false;
                };
                Some(metadata)
            };
            state.clear();
            if let Some(metadata) = metadata {
                if !state.active() {
                    return false;
                }
                state.sink.present(&metadata, None);
                state.track = Some(Track {
                    generation: order,
                    timestamp,
                    metadata,
                });
            }
        } else {
            let Some(track) = &state.track else {
                return false;
            };
            if timestamp.is_none() || timestamp != track.timestamp {
                return false;
            }
            let generation = track.generation;
            if content_type.eq_ignore_ascii_case("image/none") && body.is_empty() {
                state.pending = None;
                state.present(None);
            } else {
                let Some(mime) = parse::inline_type(content_type, body) else {
                    return false;
                };
                state.pending = Some(Job {
                    owner: owner.clone(),
                    generation,
                    order,
                    mime,
                    bytes: body.to_owned(),
                });
                self.shared.wake.notify_one();
            }
        }
        state.order = Some(order);
        true
    }

    /// Invalidate the current track and pending decode on a music FLUSH.
    /// Do not reset the connection's request watermark.
    pub fn reset(&mut self) {
        self.shared.lock().clear();
    }
}

impl Drop for NowPlaying {
    fn drop(&mut self) {
        {
            let mut state = self.shared.lock();
            state.stopped = true;
            state.clear();
        }
        self.shared.wake.notify_one();
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}

impl State {
    fn active(&mut self) -> bool {
        if Instant::now() >= self.expires {
            self.stopped = true;
            self.clear();
        }
        !self.stopped
    }

    fn clear(&mut self) {
        self.pending = None;
        if self.track.take().is_some() {
            self.sink.clear();
        }
    }

    fn present(&mut self, cover: Option<&Cover>) {
        if self.active()
            && let Some(track) = &self.track
        {
            self.sink.present(&track.metadata, cover);
        }
    }
}

impl Shared {
    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|err| err.into_inner())
    }

    fn run(&self, mut decode: impl FnMut(&str, &[u8]) -> Option<Cover>) {
        let mut state = self.lock();
        while state.active() {
            let Some(job) = state.pending.take() else {
                let timeout = state.expires.saturating_duration_since(Instant::now());
                state = self
                    .wake
                    .wait_timeout(state, timeout)
                    .unwrap_or_else(|err| err.into_inner())
                    .0;
                continue;
            };
            // No lock over codec work. Reset and replacement never wait on it.
            drop(state);
            let cover = decode(job.mime, &job.bytes);
            state = self.lock();
            if let Some(cover) = cover
                && job.owner == state.owner
                && state.order == Some(job.order)
                && state
                    .track
                    .as_ref()
                    .is_some_and(|t| t.generation == job.generation)
            {
                state.present(Some(&cover));
            }
        }
    }
}

fn rtptime(info: &str) -> Option<u32> {
    if info.len() > 128 {
        return None;
    }
    let mut timestamp = None;
    let mut sequence = None;
    for item in info.split(';') {
        let (key, value) = item.trim_ascii().split_once('=')?;
        if !value.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        match key {
            "seq" if sequence.is_none() => sequence = Some(value.parse::<u16>().ok()?),
            "rtptime" if timestamp.is_none() => timestamp = Some(value.parse().ok()?),
            _ => return None,
        }
    }
    timestamp
}

#[cfg(test)]
mod lifecycle;
#[cfg(test)]
mod tests;
