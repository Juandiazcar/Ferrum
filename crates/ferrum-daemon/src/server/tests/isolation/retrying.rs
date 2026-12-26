//! A step of the loop that panicked is tried again, after [`RETRY`] at the latest.

use super::*;

/// Nothing else would wake the loop for a connection that waits.
#[test]
fn a_connection_whose_accept_panicked_is_accepted_at_the_next_try() {
    let (mut rig, faults, _, _) = two_sessions();
    faults.set(Fault::Accept);
    rig.listener.0.lock().unwrap().push_back(Wire::with_room(usize::MAX));
    rig.daemon.accept_ready = true;
    rig.turn();
    assert_eq!((rig.daemon.clients.len(), rig.daemon.next_wait()), (1, Some(RETRY)));
    rig.turn();
    assert_eq!((rig.daemon.clients.len(), rig.daemon.must_retry), (2, false));
}

/// They stay marked until every session has its frame scheduled.
#[test]
fn the_frames_of_a_client_with_room_again_are_scheduled_at_the_next_try() {
    let (mut rig, faults, client, sessions) = two_sessions();
    let resuming = rig.daemon.clients.get_mut(&client.id).unwrap();
    (resuming.skipped_frames, resuming.has_room) = (true, true);
    let before = sessions.map(|id| rig.daemon.sessions[&id].last_frame);
    faults.set_after(1, Fault::Clock); // between the two sessions
    rig.daemon.attempt(Daemon::resume_frames);
    assert!(faults.have_struck());
    assert!(rig.daemon.next_wait().is_some_and(|wait| wait <= RETRY));
    rig.turn();
    let after = sessions.map(|id| rig.daemon.sessions[&id].last_frame);
    assert!(before.iter().zip(&after).all(|(before, after)| before < after), "a frame for each");
    let resumed = &rig.daemon.clients[&client.id];
    assert!(!resumed.skipped_frames && !resumed.has_room && !rig.daemon.must_retry);
}

/// What the loop does before it sleeps.
#[test]
fn the_timer_and_the_memory_release_are_tried_again() {
    let (mut rig, faults, _client, _) = two_sessions();
    let due = rig.clock.wall() + Duration::from_secs(3_600);
    (rig.daemon.clips_due, rig.daemon.clip_timer_at) = (Some(due), None);
    rig.timer_sets.lock().unwrap().clear();
    faults.set(Fault::Timer);
    rig.turn();
    assert!(faults.have_struck() && rig.daemon.must_retry);
    rig.turn();
    assert_eq!(*rig.timer_sets.lock().unwrap(), [due]);

    rig.until("quiet", |rig| rig.daemon.deadline().is_none());
    release_is_due(&mut rig);
    faults.set(Fault::Memory);
    assert!(rig.daemon.attempt(Daemon::next_wait).is_none());
    let again = Some(rig.clock.now() + RETRY);
    assert_eq!((rig.daemon.must_retry, rig.daemon.release.deadline()), (true, again));
    assert_eq!(rig.daemon.next_wait(), Some(RETRY), "no busy loop until then");
    rig.pass(RETRY);
    rig.turn();
    assert!(rig.daemon.next_wait().is_some_and(|wait| wait > RETRY), "only the clips' timer");
    assert_eq!(rig.daemon.release.deadline(), None);
}
