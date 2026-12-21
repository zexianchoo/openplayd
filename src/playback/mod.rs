//! Isolated control for owned, clear HLS fixtures. Not wired to the RTSP listener.
mod controller;
mod playlist;
mod sessions;
mod store;

pub use controller::{
    Command, Completion, FetchError, MAX_SEGMENT_BYTES, Output, OutputError, PlaybackController,
    Rate, RequestId, SegmentSource, Snapshot,
};
pub use sessions::{PlaybackSession, PlaybackSessions, SessionError};
pub use store::PlaylistStore;

#[derive(Debug, PartialEq, Eq)]
pub enum Error {
    InvalidPlaylist,
    PlaylistLimit,
    InvalidLanguage,
    UnknownLanguage,
    OutOfRange,
    InvalidSegment,
    Exhausted(FetchError),
    Output,
    Stopped,
}
