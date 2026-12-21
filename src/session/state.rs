use super::{
    Command::*,
    events::Event::{self, *},
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    Connected,
    Authorizing,
    Ready,
    Streaming,
    Paused,
    Closing,
    Closed,
}

impl State {
    pub(super) fn next(self, event: Event<'_>) -> Option<Self> {
        use State::*;
        match (self, event) {
            (Connected, Control(Authorize)) => Some(Authorizing),
            (Authorizing, Granted(_)) => Some(Ready),
            (Authorizing, Denied | TimedOut) => Some(Closing),
            (Ready | Streaming | Paused, Expired) => Some(Closing),
            (Ready, Control(Start)) | (Paused, Control(Resume)) => Some(Streaming),
            (Streaming, Control(Pause)) => Some(Paused),
            (Streaming | Paused, Control(Flush)) | (Streaming, Completed(_)) => Some(self),
            (Closed, Control(Stop | Eof)) => Some(Closed),
            (_, Control(Stop | Eof)) => Some(Closing),
            (Closing, Cleaned) => Some(Closed),
            _ => None,
        }
    }
}

#[test]
fn every_state_event_pair() {
    use State::*;
    let states = [
        Connected,
        Authorizing,
        Ready,
        Streaming,
        Paused,
        Closing,
        Closed,
    ];
    let [a, r, s, p, c, d] = [Authorizing, Ready, Streaming, Paused, Closing, Closed].map(Some);
    let x = None;
    // Each row lists destinations in `states` order. x means invalid.
    let cases = [
        (Control(Authorize), [a, x, x, x, x, x, x]),
        (Control(Start), [x, x, s, x, x, x, x]),
        (Control(Pause), [x, x, x, p, x, x, x]),
        (Control(Resume), [x, x, x, x, s, x, x]),
        (Control(Flush), [x, x, x, s, p, x, x]),
        (Control(Stop), [c, c, c, c, c, c, d]),
        (Control(Eof), [c, c, c, c, c, c, d]),
        (
            Granted(std::time::Duration::from_secs(1)),
            [x, r, x, x, x, x, x],
        ),
        (Denied, [x, c, x, x, x, x, x]),
        (TimedOut, [x, c, x, x, x, x, x]),
        (Expired, [x, x, c, c, c, x, x]),
        (Completed(b"ok"), [x, x, x, s, x, x, x]),
        (Cleaned, [x, x, x, x, x, d, x]),
    ];
    for (event, expected) in cases {
        for (state, next) in states.into_iter().zip(expected) {
            assert_eq!(state.next(event), next, "{state:?} + {event:?}");
        }
    }
}
