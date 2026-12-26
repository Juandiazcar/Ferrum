//! A failure in one session fails that session only (`NFR-REL-01`, `docs/02` §10): panics are
//! injected through the ports, and the daemon, its worker, the other session and the client go on.

use std::sync::mpsc::{Receiver, channel, sync_channel};

use super::*;
use crate::client::Phase;
use crate::server::lifecycle::Start;
use crate::session::pictures::TRANSFER_TIMEOUT;
use crate::worker::{Done, Job};
use faults::{Fault, Faults};

mod cleanup;
mod faults;
mod lending;
mod retrying;
mod spill;
mod terminal;

/// The daemon with two sessions of one client.
fn two_sessions() -> (Rig, Faults, TestClient, [SessionId; 2]) {
    let mut rig = Rig::new();
    let faults = Faults::into_rig(&mut rig);
    let mut client = rig.connect(PROTOCOL_VERSION);
    let sessions = [rig.session(&mut client), rig.session(&mut client)];
    rig.until("quiet", |rig| rig.daemon.deadline().is_none());
    client.receive();
    client.got.clear();
    (rig, faults, client, sessions)
}

/// The events of `session` the client got since `two_sessions`.
fn told(client: &mut TestClient, session: SessionId) -> Vec<SessionEvent> {
    client.receive();
    let of = |message: &DaemonMessage| match message {
        DaemonMessage::SessionEvent { session_id, event } if *session_id == session => {
            Some(event.clone())
        }
        _ => None,
    };
    client.got.iter().filter_map(of).collect()
}

impl Rig {
    /// `doomed` failed, `client` was told and stays, `other` goes on, and `doomed` starts again.
    fn only_failed(&mut self, client: &mut TestClient, [doomed, other]: [SessionId; 2]) {
        self.wait(client, "the failure", |m| {
            matches!(m, DaemonMessage::SessionEvent { session_id, event: SessionEvent::Failed { .. } }
                if *session_id == doomed)
        });
        assert!(self.daemon.sessions[&doomed].has_failed());
        assert!(!self.daemon.sessions[&other].has_failed());
        self.print(client, other, "alive", "alive");
        self.send(client, &ClientMessage::Restart { session_id: doomed });
        self.until("the restart", |rig| !rig.daemon.sessions[&doomed].has_failed());
        self.print(client, doomed, "again", "again");
        assert!(self.daemon.clients.contains_key(&client.id), "the client stays");
    }
}

#[test]
fn a_panic_in_one_session_fails_it_and_the_rest_goes_on() {
    for fault in [Fault::Read, Fault::Write, Fault::Resize, Fault::Cwd] {
        let (mut rig, faults, mut client, sessions) = two_sessions();
        faults.set(fault);
        let session_id = sessions[0];
        let request = match fault {
            Fault::Resize => {
                ClientMessage::Resize { session_id, viewport: Viewport { cols: 30, rows: 6 } }
            }
            Fault::Cwd => ClientMessage::RefreshCwd { session_id },
            _ => ClientMessage::Input { session_id, bytes: Bytes::new(b"x") },
        };
        rig.send(&client, &request);
        rig.only_failed(&mut client, sessions);
        assert!(faults.have_struck(), "{fault:?}");
    }
}

/// Input that waits for room is written by the loop, not by the request.
#[test]
fn a_panic_while_waiting_input_is_written_fails_the_session() {
    let (mut rig, faults, mut client, sessions) = two_sessions();
    faults.set(Fault::Full);
    rig.daemon.input(sessions[0], b"x");
    faults.set(Fault::Write);
    rig.daemon.sessions.get_mut(&sessions[0]).unwrap().writable = true;
    rig.only_failed(&mut client, sessions);
}

/// The window's cells got another size: the sessions after the one that fails learn it too.
#[test]
fn a_panic_over_the_size_of_the_cells_leaves_the_other_sessions_theirs() {
    let (mut rig, faults, mut client, sessions) = two_sessions();
    faults.set(Fault::Resize);
    rig.send(&client, &ClientMessage::CellSize { width: 10, height: 20 });
    rig.turn();
    let cell = |id| rig.daemon.sessions[&id].pty.as_ref().map(|pty| pty.resize.size().cell);
    assert_eq!(sessions.map(cell), [None, Some((10, 20))]);
    rig.only_failed(&mut client, sessions);
}

/// The clock is the only port a frame uses.
#[test]
fn a_panic_while_a_frame_is_made_fails_the_session() {
    let (mut rig, faults, mut client, sessions) = two_sessions();
    let now = rig.clock.now();
    rig.daemon.sessions.get_mut(&sessions[0]).unwrap().frame_due = Some(now);
    faults.set_after(1, Fault::Clock);
    rig.daemon.send_frames();
    rig.only_failed(&mut client, sessions);
}

#[test]
fn a_panic_over_images_that_lost_their_room_fails_the_session() {
    let (mut rig, faults, mut client, sessions) = two_sessions();
    rig.send(&client, &ClientMessage::CellSize { width: 10, height: 20 });
    rig.print(&client, sessions[0], "\x1bPq#0;2;100;0;0#0!10~\x1b\\shown", "shown");
    assert!(!rig.daemon.sessions[&sessions[0]].pictures.is_unused());
    rig.daemon.image_evictions = u64::MAX; // as if some went since the last look
    faults.set(Fault::Clock);
    rig.daemon.sync_evicted();
    rig.only_failed(&mut client, sessions);
}

#[test]
fn a_panic_over_an_image_that_is_late_fails_the_session() {
    let (mut rig, faults, mut client, sessions) = two_sessions();
    let now = rig.clock.now();
    rig.daemon.sessions.get_mut(&sessions[0]).unwrap().pictures.sent(Some((1, 1)), now);
    rig.pass(TRANSFER_TIMEOUT);
    faults.set_after(1, Fault::Clock);
    rig.daemon.expire_transfers();
    rig.only_failed(&mut client, sessions);
}

/// Every pass over the sessions goes through `each_session`.
#[test]
fn a_panic_in_a_pass_over_the_sessions_fails_that_session() {
    let (mut rig, _, mut client, sessions) = two_sessions();
    let seen = std::cell::RefCell::new(Vec::new());
    rig.daemon.each_session(
        |_| true,
        |_, id| {
            seen.borrow_mut().push(id);
            assert_ne!(id, sessions[0], "injected");
        },
    );
    assert_eq!(seen.into_inner(), sessions);
    rig.only_failed(&mut client, sessions);
}

/// Every result of the worker about a session goes through one `isolate`.
#[test]
fn a_panic_over_a_result_of_the_worker_fails_the_session() {
    let (mut rig, faults, mut client, sessions) = two_sessions();
    let session = rig.daemon.sessions.get_mut(&sessions[0]).unwrap();
    let cancel = session.pictures.begin();
    let result = Err(ferrum_vt::ImageError::Invalid);
    let (results, done) = sync_channel(1);
    results.send(Done::Decoded { session: sessions[0], result, cancel }).unwrap();
    let real = std::mem::replace(&mut rig.daemon.worker.done, done);
    faults.set(Fault::Clock);
    rig.daemon.drain_worker();
    rig.daemon.worker.done = real;
    rig.only_failed(&mut client, sessions);
}

/// One about no session is lost, and only that one: the next is still used in the same turn.
#[test]
fn a_panic_over_a_result_about_no_session_loses_that_one_only() {
    let (mut rig, faults, _client, _) = two_sessions();
    let (results, done) = sync_channel(2);
    let (settings, next) = (Box::default(), rig.clock.wall());
    results.send(Done::Settings(Some(settings))).unwrap();
    results.send(Done::Swept(Some(next))).unwrap();
    let real = std::mem::replace(&mut rig.daemon.worker.done, done);
    rig.daemon.clips_due = None;
    faults.set(Fault::Clock); // the frames that show the new cursor
    rig.daemon.drain_worker();
    rig.daemon.worker.done = real;
    assert!(faults.have_struck());
    assert_eq!(rig.daemon.clips_due, Some(next));
}

/// A session that fails while its startup command is typed does not take the request with it.
#[test]
fn a_panic_over_a_startup_command_fails_its_session_only() {
    let (mut rig, faults, _client, [first, _]) = two_sessions();
    let project = rig.daemon.sessions[&first].project;
    let (id, cwd) = (SessionId(99), rig.dir.path().to_owned());
    let (kind, size) = (crate::session::SessionKind::Terminal, ferrum_vt::Size::default());
    faults.set(Fault::Write);
    rig.daemon.launch(&Start { id, project, kind, profile: None, cwd, size }, Some("ls"));
    assert!(faults.have_struck() && rig.daemon.sessions[&id].has_failed());
}

/// The watcher does not say which exits it took out when it panics: every child is asked, and one
/// that panics then does not hide the exit of the next.
#[test]
fn a_panic_over_the_exits_loses_none() {
    let (mut rig, faults, mut client, [doomed, other]) = two_sessions();
    for fault in [Fault::TakeExited, Fault::TryWait, Fault::Exited] {
        faults.set(fault);
    }
    rig.daemon.exits_ready = true;
    rig.until("the exit", |_| {
        told(&mut client, other).contains(&SessionEvent::Exited { code: Some(0) })
    });
    let is_failure = |event: &SessionEvent| matches!(event, SessionEvent::Failed { .. });
    assert!(told(&mut client, doomed).iter().any(is_failure));
}

/// The session is listed without a process and says why, as when its program is missing; a spill
/// store that cannot be made leaves its history in memory.
#[test]
fn a_panic_while_a_session_starts_leaves_the_others() {
    let starts = [Fault::Spawn, Fault::Pid, Fault::Readiness, Fault::SetNotify, Fault::Watch];
    for fault in starts.into_iter().chain([Fault::Spill]) {
        let (mut rig, faults, mut client, [_, other]) = two_sessions();
        faults.set(fault);
        let third = rig.session(&mut client);
        assert!(faults.have_struck());
        let session = &rig.daemon.sessions[&third];
        let has_started = fault == Fault::Spill;
        assert_eq!(
            (session.pty.is_some(), session.start_failure.is_none()),
            (has_started, has_started),
            "{fault:?}"
        );
        rig.print(&client, other, "alive", "alive");
    }
}

/// What fails outside a session costs the client that asked its connection, nothing more.
#[test]
fn a_panic_over_a_request_ends_that_client_only() {
    let (mut rig, faults, client, [session, _]) = two_sessions();
    let other = rig.connect(PROTOCOL_VERSION);
    let name = Text::new("p");
    rig.send(&client, &ClientMessage::CreateProject { name, roots: List::default() });
    faults.set(Fault::Clock);
    rig.daemon.serve_clients();
    assert!(faults.have_struck());
    rig.turn();
    assert!(!rig.daemon.clients.contains_key(&client.id));
    rig.print(&other, session, "alive", "alive");
}

/// Also of a request that waited for its turn.
#[test]
fn a_panic_over_a_request_that_waited_ends_that_client_only() {
    let (mut rig, faults, client, [session, _]) = two_sessions();
    let other = rig.connect(PROTOCOL_VERSION);
    let now = rig.clock.now();
    while rig.daemon.waiting.allow(client.id, now) {}
    let name = Text::new("p");
    rig.send(&client, &ClientMessage::CreateProject { name, roots: List::default() });
    rig.daemon.serve_clients();
    assert!(!rig.daemon.waiting.is_empty());
    rig.pass(Duration::from_secs(1));
    faults.set(Fault::Clock);
    rig.daemon.run_waiting();
    assert!(faults.have_struck());
    rig.turn();
    assert!(!rig.daemon.clients.contains_key(&client.id));
    rig.print(&other, session, "alive", "alive");
}

/// So does a connection that panics.
#[test]
fn a_panic_in_a_connection_ends_that_client_only() {
    for fault in [Fault::Receive, Fault::Send] {
        let (mut rig, faults, client, [session, _]) = two_sessions();
        let other = rig.connect(PROTOCOL_VERSION);
        faults.set(fault);
        if fault == Fault::Send {
            rig.daemon.replies.push((client.id, DaemonMessage::Synced));
        } else {
            rig.send(&client, &ClientMessage::CellSize { width: 10, height: 20 });
        }
        rig.turn();
        assert!(faults.have_struck() && !rig.daemon.clients.contains_key(&client.id), "{fault:?}");
        rig.print(&other, session, "alive", "alive");
    }
}

/// The clients that go in the same turn all go.
#[test]
fn a_panic_over_a_connection_that_is_gone_keeps_no_other() {
    for fault in [Fault::Deregister, Fault::DropConnection] {
        let (mut rig, faults, client, _) = two_sessions();
        let other = rig.connect(PROTOCOL_VERSION);
        faults.set(fault);
        for gone in [client.id, other.id] {
            rig.daemon.clients.get_mut(&gone).unwrap().phase = Phase::Closing;
        }
        rig.turn();
        assert!(faults.have_struck() && rig.daemon.clients.is_empty(), "{fault:?}");
    }
}

#[test]
fn a_connection_that_panics_before_its_handshake_is_closed() {
    for fault in [Fault::Register, Fault::Peer] {
        let (mut rig, faults, client, [session, _]) = two_sessions();
        faults.set(fault);
        let wire = Wire::with_room(usize::MAX);
        wire.pipe().input.push(0);
        rig.listener.0.lock().unwrap().push_back(wire);
        rig.daemon.accept_ready = true;
        rig.until("its end", |rig| faults.have_struck() && rig.daemon.clients.len() == 1);
        rig.print(&client, session, "alive", "alive");
    }
}

/// One cycle of the loop, which does not sleep.
fn cycle(rig: &mut Rig) {
    rig.pass(TURN);
    rig.daemon.waker.wake().unwrap();
    let goes_on = rig.daemon.cycle(&mut Events::with_capacity(8)).unwrap();
    assert!(goes_on, "the daemon ended");
}

/// Freed memory is given back in the next cycle.
fn release_is_due(rig: &mut Rig) {
    rig.daemon.release = ReleaseTimer::default();
    rig.daemon.release.session_closed();
    let _is_due =
        rig.daemon.release.start(rig.clock.now().checked_sub(Duration::from_secs(1)).unwrap());
}

/// Whatever a panic of the clock interrupts in a cycle of the loop, the next one goes on; without
/// sessions and clients too, when the loop asks whether it is done.
#[test]
fn a_panic_of_the_clock_anywhere_in_the_loop_does_not_end_it() {
    let (busy, busy_faults, _, _) = two_sessions();
    let mut idle = Rig::new();
    let idle_faults = Faults::into_rig(&mut idle);
    for (mut rig, faults) in [(busy, busy_faults), (idle, idle_faults)] {
        for calls in 0.. {
            release_is_due(&mut rig);
            rig.daemon.clips_due = Some(rig.clock.wall());
            faults.set_after(calls, Fault::Clock);
            cycle(&mut rig);
            if !faults.have_struck() {
                assert!(calls > 5, "{calls} looks at the clock in a cycle");
                break;
            }
        }
    }
}

/// A sweep that waits for the test, so the worker takes no other job.
struct Held(Mutex<Receiver<()>>);

impl ClipSweep for Held {
    fn sweep(&self, _: SystemTime) -> Option<SystemTime> {
        self.0.lock().unwrap().recv().unwrap();
        None
    }
}

/// `NFR-PERF-06`: with more jobs than the worker's queue holds the loop sleeps until there is
/// room, which jobs without a result make too.
#[test]
fn a_full_worker_does_not_keep_the_loop_awake() {
    /// More than the worker's queue and one turn take.
    const JOBS: usize = 200;
    let mut rig = Rig::new();
    let _client = rig.connect(PROTOCOL_VERSION);
    rig.until("quiet", |rig| rig.daemon.deadline().is_none());
    let (release, held) = channel();
    rig.daemon.submit(Job::Sweep(Arc::new(Held(Mutex::new(held))), SystemTime::now()));
    for job in 0..JOBS {
        rig.daemon.submit(Job::Remove(rig.dir.join(format!("none-{job}"))));
    }
    rig.turn();
    assert!(!rig.daemon.backlog.is_empty());
    assert_eq!(rig.daemon.deadline(), None, "nothing to do until the worker has room");
    release.send(()).unwrap();
    let (start, mut events) = (Instant::now(), Events::with_capacity(8));
    while !rig.daemon.backlog.is_empty() {
        rig.daemon.poll.poll(&mut events, Some(DEADLINE)).unwrap();
        assert!(start.elapsed() < DEADLINE, "nobody woke the loop");
        rig.turn();
    }
}

/// `docs/10` §2: with too many jobs before it a change waits until the worker did some.
#[test]
fn a_change_waits_for_room_in_the_backlog() {
    let mut rig = Rig::new();
    let client = rig.connect(PROTOCOL_VERSION);
    let (release, held) = channel();
    rig.daemon.submit(Job::Sweep(Arc::new(Held(Mutex::new(held))), SystemTime::now()));
    for job in 0..400 {
        rig.daemon.submit(Job::Remove(rig.dir.join(format!("none-{job}"))));
    }
    assert!(rig.daemon.is_backlog_full());
    let roots = List::new(vec![Text::new(rig.dir.path().to_string_lossy())]).unwrap();
    rig.send(&client, &ClientMessage::CreateProject { name: Text::new("p"), roots });
    rig.daemon.serve_clients();
    assert!(rig.daemon.projects.order().is_empty() && !rig.daemon.waiting.is_empty());
    release.send(()).unwrap();
    rig.until("the project", |rig| rig.daemon.projects.order().len() == 1);
}

/// The rows of the client stay as many as it shows.
#[test]
fn a_failed_session_keeps_its_size() {
    let (mut rig, faults, client, [doomed, _]) = two_sessions();
    let viewport = Viewport { cols: 30, rows: 6 };
    rig.send(&client, &ClientMessage::Resize { session_id: doomed, viewport });
    rig.until("the size", |rig| rig.daemon.sessions[&doomed].pending_size.is_none());
    faults.set(Fault::Read);
    rig.send(&client, &ClientMessage::Input { session_id: doomed, bytes: Bytes::new(b"x") });
    rig.until("the failure", |rig| rig.daemon.sessions[&doomed].has_failed());
    let term = rig.daemon.sessions[&doomed].term.as_deref().unwrap();
    assert_eq!(term.size(), ferrum_vt::Size::new(30, 6));
}

/// A loop that comes late to each frame still sends them at their rate (`NFR-PERF-04`).
#[test]
fn late_turns_do_not_slow_the_frames_down() {
    let mut rig = Rig::new();
    let mut client = rig.connect(PROTOCOL_VERSION);
    let session = rig.session(&mut client);
    rig.until("quiet", |rig| rig.daemon.deadline().is_none());
    let start = rig.clock.now();
    let (mut frames, mut last) = (0, None);
    while rig.clock.now() < start + Duration::from_secs(1) {
        rig.daemon.schedule_frame(session);
        rig.pass(Duration::from_millis(10));
        let state = rig.daemon.sessions.get_mut(&session).unwrap();
        state.term.as_mut().unwrap().parse(b"x\r\n");
        rig.daemon.send_frames();
        let sent = rig.daemon.sessions[&session].last_frame;
        if sent != last {
            frames += 1;
            last = sent;
        }
    }
    assert!((59..=61).contains(&frames), "{frames} frames in a second");
}

/// Each interval has one frame at most, and a frame late in its own is not followed at once.
#[test]
fn a_late_frame_keeps_its_distance_from_the_next() {
    let mut rig = Rig::new();
    let mut client = rig.connect(PROTOCOL_VERSION);
    let session = rig.session(&mut client);
    rig.until("quiet", |rig| rig.daemon.deadline().is_none());
    rig.pass(Duration::from_secs(1));
    let mut sent = Vec::new();
    // Now and then a turn comes almost an interval late to its frame, the others soon.
    for turn in 0..3_000 {
        rig.daemon.schedule_frame(session);
        rig.pass(Duration::from_micros(if turn % 100 == 0 { 16_300 } else { 200 }));
        let state = rig.daemon.sessions.get_mut(&session).unwrap();
        state.term.as_mut().unwrap().parse(b"x\r\n");
        let before = state.frame_sent;
        rig.daemon.send_frames();
        if rig.daemon.sessions[&session].frame_sent != before {
            sent.push(rig.clock.now());
        }
    }
    let interval = rig.daemon.config.frame_interval();
    let is_apart = |pair: &[Instant]| pair[1].duration_since(pair[0]) >= interval / 2;
    assert!(sent.windows(2).all(is_apart), "{sent:?}");
    let slot = |at: &Instant| at.duration_since(sent[0]).as_nanos() / interval.as_nanos();
    let slots: Vec<u128> = sent.iter().map(slot).collect();
    assert!(slots.windows(2).all(|pair| pair[1] > pair[0]), "two in one interval: {slots:?}");
}
