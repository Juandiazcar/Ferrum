//! A session that ends while its terminal is lent to the worker, and is started again.

use super::*;
use crate::history::Replay;

/// The first session with a long history, lent for a resize to a worker that waits for the test.
fn lent() -> (Rig, Faults, TestClient, [SessionId; 2], std::sync::mpsc::Sender<()>) {
    let (mut rig, faults, client, sessions) = two_sessions();
    let lines = format!("{}old-end\r\n", "old\r\n".repeat(3_000));
    rig.print(&client, sessions[0], &lines, "old-end");
    rig.until("quiet", |rig| rig.daemon.deadline().is_none());
    let (release, held) = channel();
    rig.daemon.submit(Job::Sweep(Arc::new(Held(Mutex::new(held))), SystemTime::now()));
    let viewport = Viewport { cols: 30, rows: 6 };
    rig.send(&client, &ClientMessage::Resize { session_id: sessions[0], viewport });
    rig.turn();
    assert!(rig.daemon.sessions[&sessions[0]].term.is_none(), "lent");
    (rig, faults, client, sessions, release)
}

fn dump(rig: &Rig, id: SessionId) -> String {
    rig.daemon.sessions[&id].term.as_deref().map(ferrum_vt::Terminal::dump).unwrap_or_default()
}

/// Until the worker did all it was given: a project is made through it.
fn worker_is_done(rig: &mut Rig, client: &mut TestClient) {
    let _through = rig.session(client);
}

#[test]
fn the_terminal_of_a_failed_session_does_not_come_back() {
    let (mut rig, faults, mut client, [doomed, _], release) = lent();
    let loan = Arc::clone(&rig.daemon.sessions[&doomed].reflow_cancel);
    faults.set(Fault::Write);
    rig.send(&client, &ClientMessage::Input { session_id: doomed, bytes: Bytes::new(b"x") });
    rig.turn();
    assert!(rig.daemon.sessions[&doomed].has_failed());
    assert!(loan.load(Ordering::Acquire), "its reflow is stopped");
    rig.send(&client, &ClientMessage::Restart { session_id: doomed });
    rig.turn();
    rig.print(&client, doomed, "fresh", "fresh");
    faults.set(Fault::DropSpill); // of the terminal that comes back
    release.send(()).unwrap();
    worker_is_done(&mut rig, &mut client);
    assert!(faults.have_struck() && !rig.daemon.sessions[&doomed].has_failed());
    let dump = dump(&rig, doomed);
    assert!(dump.contains("fresh") && !dump.contains("old"), "{dump}");
}

/// Its session failed meanwhile and has another terminal: what was read is dropped at once.
#[test]
fn a_history_read_for_a_failed_session_goes_no_further() {
    let (mut rig, faults, _client, [session, _]) = two_sessions();
    let term = rig.daemon.new_term(session, ferrum_vt::Size::default());
    let replay = Box::new(Replay::new(session, term, rig.dir.join("history")));
    let (results, done) = sync_channel(1);
    results.send(Done::Replaying(replay)).unwrap();
    let real = std::mem::replace(&mut rig.daemon.worker.done, done);
    faults.set(Fault::DropSpill);
    rig.daemon.drain_worker();
    rig.daemon.worker.done = real;
    assert!(faults.have_struck() && !rig.daemon.sessions[&session].has_failed());
}

/// A program that ended by itself leaves its history to the next one, whose output comes after it.
#[test]
fn a_restart_waits_for_the_terminal_that_is_lent() {
    let (mut rig, _, client, [session_id, _], release) = lent();
    let session = rig.daemon.sessions.get_mut(&session_id).unwrap();
    session.status = ferrum_proto::SessionStatus::Exited { code: Some(0) };
    rig.send(&client, &ClientMessage::Restart { session_id });
    rig.send(&client, &ClientMessage::Input { session_id, bytes: Bytes::new(b"fresh") });
    rig.turn();
    assert_eq!(dump(&rig, session_id), "", "it is still lent");
    release.send(()).unwrap();
    rig.until("the new output", |rig| dump(rig, session_id).contains("fresh"));
    let dump = dump(&rig, session_id);
    assert!(dump.find("old-end") < dump.find("fresh") && dump.contains("old-end"), "{dump}");
}

/// The widths `client` was told since `new`, after `widths`; every row has the last one.
fn check_widths(client: &TestClient, new: usize, widths: &mut Vec<u16>) {
    for message in &client.got[new..] {
        let (rows, told) = match message {
            DaemonMessage::Snapshot(s) => (&s.rows, Some(s.viewport.cols)),
            DaemonMessage::Damage(damage) => (&damage.rows, None),
            _ => continue,
        };
        widths.extend(told);
        for row in rows.rows() {
            assert_eq!(Some(&row.unwrap().1.cols()), widths.last());
        }
    }
}

/// A reflow that gives way to a newer size leaves the terminal at a width no client was told: the
/// frame that is due then says the size of its rows.
#[test]
fn every_row_has_the_width_of_the_last_snapshot() {
    let (mut rig, _, mut client, [session_id, _], release) = lent();
    client.receive();
    client.got.clear();
    let viewport = Viewport { cols: 40, rows: 6 };
    rig.send(&client, &ClientMessage::Resize { session_id, viewport });
    rig.send(&client, &ClientMessage::Input { session_id, bytes: Bytes::new(b"fresh") });
    rig.turn();
    release.send(()).unwrap();
    let mut widths = vec![SCREEN.cols];
    rig.until("the last size", |rig| {
        rig.daemon.schedule_frame(session_id);
        let new = client.receive();
        check_widths(&client, new, &mut widths);
        widths.last() == Some(&40)
    });
    assert_eq!(widths, [SCREEN.cols, 30, 40], "the size it gave way at was shown too");
}

/// A session that fails while a size waits gets a terminal of that size, which no client was told.
#[test]
fn a_session_that_failed_in_a_resize_tells_its_size() {
    let Viewport { cols, rows } = SCREEN;
    tells_its_size_after_a_failure(Viewport { cols: 30, rows: 6 });
    tells_its_size_after_a_failure(Viewport { cols: 30, rows });
    tells_its_size_after_a_failure(Viewport { cols, rows: 6 });
}

fn tells_its_size_after_a_failure(viewport: Viewport) {
    let (mut rig, faults, mut client, [session_id, _], _release) = lent();
    rig.send(&client, &ClientMessage::Resize { session_id, viewport });
    rig.turn();
    client.receive();
    client.got.clear();
    faults.set(Fault::Write);
    rig.send(&client, &ClientMessage::Input { session_id, bytes: Bytes::new(b"x") });
    rig.turn();
    assert!(rig.daemon.sessions[&session_id].has_failed());
    rig.send(&client, &ClientMessage::Restart { session_id });
    rig.turn();
    rig.print(&client, session_id, "fresh", "fresh");
    let mut widths = vec![SCREEN.cols];
    rig.until("the new size", |_| {
        let new = client.receive();
        check_widths(&client, new, &mut widths);
        let is_told =
            |m: &DaemonMessage| matches!(m, DaemonMessage::Snapshot(s) if s.viewport == viewport);
        client.got[new..].iter().any(is_told)
    });
}
