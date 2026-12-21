//! T3 specification-only fixtures. No real provider, sink, clock or transport.
use openplayd::{
    auth::{Decision, Provider},
    session::{
        Command::*, ConnectionId, Effect, Error, MAX_BYTES, MAX_EFFECTS, Phase, Registry,
        SessionId, Shutdown, State,
    },
};
use std::{cell::RefCell, io, rc::Rc, task::Poll, time::Duration};

const SECOND: Duration = Duration::from_secs(1);
const ALLOW: Poll<Decision> = Poll::Ready(Decision::Granted {
    expires_at: Duration::from_secs(10),
});

#[derive(Clone)]
struct Policy(Rc<RefCell<Poll<Decision>>>);

impl Provider for Policy {
    fn poll(&mut self, _: Duration) -> Poll<Decision> {
        *self.0.borrow()
    }
}

#[derive(Clone, Default)]
struct Record(Rc<RefCell<Vec<Phase>>>);

impl Shutdown for Record {
    fn run(&mut self, phase: Phase) -> io::Result<()> {
        self.0.borrow_mut().push(phase);
        Ok(())
    }
}

impl Record {
    fn assert_cleaned_once(&self) {
        assert_eq!(
            *self.0.borrow(),
            [
                Phase::CancelReaders,
                Phase::UnblockWrites,
                Phase::StopOutput,
                Phase::JoinWorkers
            ]
        );
    }
}

type Sessions = Registry<Policy, Record>;

fn connect(
    sessions: &mut Sessions,
    connection: u64,
    decision: Poll<Decision>,
) -> (SessionId, Policy, Record) {
    let policy = Policy(Rc::new(RefCell::new(decision)));
    let record = Record::default();
    let id = sessions
        .connect(ConnectionId(connection), policy.clone(), record.clone())
        .unwrap();
    (id, policy, record)
}

fn start(sessions: &mut Sessions, id: &SessionId) {
    sessions.step(id, Authorize).unwrap();
    sessions.advance_to(Duration::ZERO).unwrap();
    assert_eq!(sessions.state(id), Some(State::Ready));
    sessions.step(id, Start).unwrap();
    assert_eq!(sessions.pop_effect(id).unwrap().1, Effect::Start);
}

#[test]
fn denied_and_timed_out_sessions_cannot_request_output() {
    for decision in [
        Poll::Ready(Decision::Denied),
        Poll::Pending,
        Poll::Ready(Decision::Granted {
            expires_at: Duration::ZERO,
        }),
    ] {
        let mut sessions = Sessions::new(2, SECOND);
        let (other, _, other_record) = connect(&mut sessions, 1, ALLOW);
        start(&mut sessions, &other);
        let (id, policy, record) = connect(&mut sessions, 2, decision);
        assert!(matches!(
            sessions.step(&id, Start),
            Err(Error::InvalidTransition)
        ));
        assert_eq!(sessions.state(&id), Some(State::Connected));
        sessions.step(&id, Authorize).unwrap();
        assert!(matches!(
            sessions.step(&id, Start),
            Err(Error::InvalidTransition)
        ));
        assert_eq!(sessions.state(&id), Some(State::Authorizing));
        assert_eq!(sessions.ticket(&id), None);
        assert_eq!(sessions.pop_effect(&id), None);
        sessions.advance_to(Duration::ZERO).unwrap();
        if decision == Poll::Pending {
            assert_eq!(sessions.state(&id), Some(State::Authorizing));
            // A result first observed at the deadline cannot win the race.
            *policy.0.borrow_mut() = ALLOW;
            sessions.advance_to(SECOND).unwrap();
        }
        assert_eq!(sessions.state(&id), None);
        assert_eq!(sessions.pop_effect(&id), None);
        record.assert_cleaned_once();
        assert_eq!(sessions.state(&other), Some(State::Streaming));
        assert!(other_record.0.borrow().is_empty());
    }
}

#[test]
fn pending_grant_before_deadline_permits_ordered_effects() {
    let mut sessions = Sessions::new(1, 2 * SECOND);
    let (id, policy, _) = connect(&mut sessions, 1, Poll::Pending);
    sessions.step(&id, Authorize).unwrap();
    sessions.advance_to(Duration::ZERO).unwrap();
    *policy.0.borrow_mut() = ALLOW;
    sessions.advance_to(SECOND).unwrap();
    assert_eq!(sessions.state(&id), Some(State::Ready));
    assert_eq!(sessions.pop_effect(&id), None);
    for command in [Start, Pause, Resume] {
        sessions.step(&id, command).unwrap();
    }
    let ticket = sessions.ticket(&id).unwrap();
    for effect in [Effect::Start, Effect::Pause, Effect::Resume] {
        assert_eq!(sessions.pop_effect(&id), Some((ticket.clone(), effect)));
    }
    assert_eq!(sessions.pop_effect(&id), None);
}

#[test]
fn eof_during_startup_and_late_stop_cannot_touch_reused_slot() {
    let mut sessions = Sessions::new(1, SECOND);
    let (id, policy, record) = connect(&mut sessions, 7, Poll::Pending);
    sessions.step(&id, Authorize).unwrap();
    sessions.advance_to(Duration::ZERO).unwrap();
    sessions.step(&id, Eof).unwrap();
    *policy.0.borrow_mut() = ALLOW;
    let (next, _, next_record) = connect(&mut sessions, 7, ALLOW);
    for event in [Stop, Stop, Eof] {
        sessions.step(&id, event).unwrap();
    }
    sessions.advance_to(SECOND).unwrap();
    assert_eq!(sessions.state(&next), Some(State::Connected));
    assert_eq!(sessions.state(&id), None);
    record.assert_cleaned_once();
    drop(sessions);
    next_record.assert_cleaned_once();
}

#[test]
fn two_senders_flush_and_reconnect_isolate_owned_completions() {
    let mut sessions = Sessions::new(2, SECOND);
    let (a, _, a_record) = connect(&mut sessions, 1, ALLOW);
    let (b, _, _) = connect(&mut sessions, 2, ALLOW);
    start(&mut sessions, &a);
    start(&mut sessions, &b);
    let old = sessions.ticket(&a).unwrap();
    let other = sessions.ticket(&b).unwrap();
    let mut input = [1, 2];
    sessions.complete(&old, &input).unwrap();
    input[0] = 3;
    sessions.complete(&other, &input).unwrap();
    input.fill(0);
    sessions.step(&a, Flush).unwrap();
    let fresh = sessions.ticket(&a).unwrap();
    assert_ne!(fresh, old);
    sessions.complete(&old, b"late").unwrap();
    assert_eq!(
        sessions.pop_effect(&a),
        Some((fresh, Effect::Reset(State::Streaming)))
    );
    assert_eq!(sessions.pop_effect(&a), None);
    assert_eq!(
        sessions.pop_effect(&b),
        Some((other, Effect::Completed(Box::new([3, 2]))))
    );
    sessions.step(&a, Stop).unwrap();
    sessions.step(&a, Stop).unwrap();
    a_record.assert_cleaned_once();
    let (replacement, _, _) = connect(&mut sessions, 1, ALLOW);
    start(&mut sessions, &replacement);
    sessions.complete(&old, b"late again").unwrap();
    assert_eq!(sessions.pop_effect(&replacement), None);
    assert_eq!(sessions.late_drops(), 2);
}

#[test]
fn grant_expiry_cancels_queued_work_even_when_paused() {
    let mut sessions = Sessions::new(1, SECOND);
    let (id, _, record) = connect(&mut sessions, 1, ALLOW);
    start(&mut sessions, &id);
    sessions.step(&id, Pause).unwrap();
    sessions.advance_to(9 * SECOND).unwrap();
    assert_eq!(sessions.state(&id), Some(State::Paused));
    sessions.advance_to(10 * SECOND).unwrap();
    assert_eq!(sessions.pop_effect(&id), None);
    assert_eq!(sessions.state(&id), None);
    record.assert_cleaned_once();
}

#[test]
fn stale_work_cannot_cross_registry_restart() {
    let mut before = Sessions::new(1, SECOND);
    let (old, _, _) = connect(&mut before, 1, ALLOW);
    start(&mut before, &old);
    let ticket = before.ticket(&old).unwrap();
    drop(before);

    let mut after = Sessions::new(1, SECOND);
    let (new, _, _) = connect(&mut after, 1, ALLOW);
    start(&mut after, &new);
    after.complete(&ticket, b"old").unwrap();
    assert_eq!(after.pop_effect(&new), None);
    after.step(&old, Eof).unwrap();
    assert_eq!(after.state(&new), Some(State::Streaming));
}

#[test]
fn full_queue_never_blocks_flush_or_shutdown() {
    let mut sessions = Sessions::new(1, SECOND);
    let (id, _, record) = connect(&mut sessions, 1, ALLOW);
    start(&mut sessions, &id);
    let ticket = sessions.ticket(&id).unwrap();
    assert!(matches!(
        sessions.complete(&ticket, &[0; MAX_BYTES + 1]),
        Err(Error::QueueFull)
    ));
    sessions.complete(&ticket, &[1; MAX_BYTES]).unwrap();
    assert!(matches!(
        sessions.complete(&ticket, &[2]),
        Err(Error::QueueFull)
    ));
    sessions.pop_effect(&id).unwrap();
    for _ in 0..MAX_EFFECTS {
        sessions.complete(&ticket, &[3]).unwrap();
    }
    assert!(matches!(sessions.step(&id, Pause), Err(Error::QueueFull)));
    assert_eq!(sessions.state(&id), Some(State::Streaming));
    sessions.step(&id, Flush).unwrap();
    let fresh = sessions.ticket(&id).unwrap();
    sessions.complete(&fresh, &[4; MAX_BYTES]).unwrap();
    for _ in 2..MAX_EFFECTS {
        sessions.complete(&fresh, &[]).unwrap();
    }
    assert!(matches!(
        sessions.complete(&fresh, &[]),
        Err(Error::QueueFull)
    ));
    sessions.step(&id, Stop).unwrap();
    record.assert_cleaned_once();
}

#[test]
fn admission_and_clock_errors_do_not_replace_or_extend_pending_policy() {
    let mut sessions = Sessions::new(1, 2 * SECOND);
    let (id, policy, record) = connect(&mut sessions, 1, Poll::Pending);
    assert!(matches!(
        sessions.connect(ConnectionId(1), policy.clone(), Record::default()),
        Err(Error::DuplicateConnection)
    ));
    assert!(matches!(
        sessions.connect(ConnectionId(2), policy, Record::default()),
        Err(Error::RegistryFull)
    ));
    sessions.advance_to(SECOND).unwrap();
    sessions.step(&id, Authorize).unwrap();
    sessions.advance_to(2 * SECOND).unwrap();
    assert!(matches!(
        sessions.advance_to(SECOND),
        Err(Error::TimeReversed)
    ));
    assert!(matches!(
        sessions.step(&id, Authorize),
        Err(Error::InvalidTransition)
    ));
    sessions.advance_to(3 * SECOND).unwrap();
    record.assert_cleaned_once();
}

#[test]
fn shutdown_attempts_every_phase_and_owner_after_failure() {
    struct Failing(Record);
    impl Shutdown for Failing {
        fn run(&mut self, phase: Phase) -> io::Result<()> {
            self.0.run(phase)?;
            Err(io::Error::other(format!("{phase:?}")))
        }
    }
    let mut sessions = Registry::new(2, SECOND);
    let records = [Record::default(), Record::default()];
    for (connection, record) in records.iter().enumerate() {
        sessions
            .connect(
                ConnectionId(connection as u64),
                Policy(Rc::new(RefCell::new(ALLOW))),
                Failing(record.clone()),
            )
            .unwrap();
    }
    assert!(
        matches!(sessions.shutdown(), Err(Error::Shutdown(e)) if e.to_string() == "CancelReaders")
    );
    sessions.shutdown().unwrap();
    drop(sessions);
    for record in records {
        record.assert_cleaned_once();
    }
}
