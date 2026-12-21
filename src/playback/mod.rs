//! Local clear HLS control and ordered TS output, independent of RTSP.
mod controller;
mod local;
mod playlist;
mod sessions;
mod store;

pub use controller::{
    Command, Completion, FetchError, MAX_SEGMENT_BYTES, Output, OutputError, PlaybackController,
    Rate, RequestId, SegmentSource, Snapshot,
};
pub use local::write_hls;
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
