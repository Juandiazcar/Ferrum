//! The end of a session panics too: it is still listed, or gone, as its clients were told, its
//! program is ended, and it can be closed or started again.

use super::*;

/// The steps that take a session apart.
const STEPS: [Fault; 6] = [
    Fault::Readiness,
    Fault::Unwatch,
    Fault::DropReader,
    Fault::DropWriter,
    Fault::DropResize,
    Fault::DropSpill,
];

/// Until the program of a session was closed on the worker.
fn closes(rig: &mut Rig, reached: &Faults) {
    rig.until("the program's end", |_| reached.have_struck());
}

#[test]
fn a_failed_session_is_cleaned_up_whatever_panics() {
    for step in STEPS {
        let (mut rig, faults, mut client, sessions) = two_sessions();
        rig.daemon.sessions.get_mut(&sessions[0]).unwrap().readable = true;
        for fault in [Fault::Read, step, Fault::Close] {
            faults.set(fault);
        }
        rig.turn();
        closes(&mut rig, &faults);
        rig.only_failed(&mut client, sessions);
    }
}

/// The output ends, or the exit is seen first: either way the client is told.
#[test]
fn a_session_whose_end_panics_stays_and_is_failed() {
    for step in [Fault::Readiness, Fault::Unwatch, Fault::DropReader, Fault::DropResize] {
        let (mut rig, faults, mut client, sessions) = two_sessions();
        let session = rig.daemon.sessions.get_mut(&sessions[0]).unwrap();
        session.pty.as_mut().unwrap().child = None; // dropped: the output ends
        session.readable = true;
        faults.set(step);
        rig.turn();
        assert!(faults.have_struck(), "{step:?}");
        rig.only_failed(&mut client, sessions);
    }
    for step in [Fault::Unwatch, Fault::DropWriter] {
        let (mut rig, faults, mut client, sessions) = two_sessions();
        for fault in [Fault::TakeExited, Fault::Exited, step, Fault::Close] {
            faults.set(fault);
        }
        rig.daemon.exits_ready = true;
        rig.turn();
        closes(&mut rig, &faults);
        rig.only_failed(&mut client, sessions);
    }
}

/// No half-closed session: its clients are told, and its project forgets it.
#[test]
fn a_session_is_closed_whatever_panics() {
    for step in STEPS {
        let (mut rig, faults, mut client, [doomed, other]) = two_sessions();
        faults.set(step);
        faults.set(Fault::Close);
        rig.send(&client, &ClientMessage::CloseSession { session_id: doomed });
        rig.until("the end", |_| told(&mut client, doomed) == [SessionEvent::Closed]);
        closes(&mut rig, &faults);
        assert!(!rig.daemon.sessions.contains_key(&doomed), "{step:?}");
        assert!(rig.daemon.projects.owner_of(doomed.0).is_none(), "{step:?}");
        assert!(rig.daemon.clients.contains_key(&client.id), "{step:?}: the client stays");
        // The worker outlives the panic in the close: a project is made through it.
        let _third = rig.session(&mut client);
        rig.print(&client, other, "alive", "alive");
    }
}

/// The program ended and its output did not: the restart takes the rest apart.
#[test]
fn a_session_is_restarted_whatever_panics() {
    for step in STEPS {
        let (mut rig, faults, client, [doomed, _]) = two_sessions();
        rig.print(&client, doomed, "before\r\n", "before");
        let session = rig.daemon.sessions.get_mut(&doomed).unwrap();
        session.status = ferrum_proto::SessionStatus::Exited { code: None };
        faults.set(step);
        rig.send(&client, &ClientMessage::Restart { session_id: doomed });
        rig.turn();
        assert!(faults.have_struck(), "{step:?}");
        assert_eq!(rig.daemon.sessions[&doomed].status, ferrum_proto::SessionStatus::Running);
        rig.print(&client, doomed, "after", "after");
        assert!(rig.daemon.sessions[&doomed].term.as_deref().unwrap().dump().contains("before"));
        assert!(rig.daemon.clients.contains_key(&client.id), "{step:?}: the client stays");
    }
}
