//! Freed memory goes back to the OS (`docs/03` §3 rule 7) once after large work, with no wake-up
//! at rest (`NFR-PERF-06`).

use super::*;

/// Counts the releases.
#[derive(Clone, Default)]
struct Releases(Arc<AtomicUsize>);

impl MemoryRelease for Releases {
    fn release(&self) {
        self.0.fetch_add(1, Ordering::Relaxed);
    }
}

#[test]
fn a_closed_session_gives_its_memory_back_once() {
    let mut rig = Rig::new();
    let releases = Releases::default();
    rig.daemon.ports.memory = Box::new(releases.clone());
    let count = || releases.0.load(Ordering::Relaxed);
    let mut client = rig.connect(PROTOCOL_VERSION);
    let session = rig.session(&mut client);
    rig.until("quiet", |rig| rig.daemon.deadline().is_none());
    assert_eq!((count(), rig.daemon.release.deadline()), (0, None), "nothing was freed yet");

    rig.send(&client, &ClientMessage::CloseSession { session_id: session });
    rig.until("closed", |rig| rig.daemon.sessions.is_empty() && rig.daemon.deadline().is_none());
    assert_eq!(count(), 0, "not in the middle of the work");
    let _wait = rig.daemon.next_wait();
    assert!(rig.daemon.release.deadline().is_some(), "the loop wakes up for it");
    rig.pass(Duration::from_secs(1));
    let _wait = rig.daemon.next_wait();
    assert_eq!((count(), rig.daemon.release.deadline()), (1, None), "and then sleeps");
}

/// A closed session's memory does not wait for the pause of another that prints.
#[test]
fn a_closed_session_gives_its_memory_back_beside_output() {
    for every in [20, 100, 1_000].map(Duration::from_millis) {
        let mut rig = Rig::new();
        let releases = Releases::default();
        rig.daemon.ports.memory = Box::new(releases.clone());
        let mut client = rig.connect(PROTOCOL_VERSION);
        let (busy, closed) = (rig.session(&mut client), rig.session(&mut client));
        rig.until("quiet", |rig| rig.daemon.deadline().is_none());
        rig.send(&client, &ClientMessage::CloseSession { session_id: closed });
        rig.until("closed", |rig| rig.daemon.sessions.len() == 1);
        let end = rig.clock.now() + Duration::from_secs(3);
        let mut next = rig.clock.now();
        while rig.clock.now() < end {
            if rig.clock.now() >= next {
                next = rig.clock.now() + every;
                let bytes = Bytes::new(b"x");
                rig.send(&client, &ClientMessage::Input { session_id: busy, bytes });
            }
            let _wait = rig.daemon.next_wait();
            rig.pass(Duration::from_millis(1)); // the turns between two frames
            rig.daemon.turn();
        }
        assert_eq!(releases.0.load(Ordering::Relaxed), 1, "output every {every:?}");
    }
}

/// Nor for a session that always has more to read, beside which the loop never sleeps.
#[test]
fn a_closed_session_gives_its_memory_back_beside_output_without_a_pause() {
    let mut rig = Rig::new();
    let releases = Releases::default();
    rig.daemon.ports.memory = Box::new(releases.clone());
    let mut client = rig.connect(PROTOCOL_VERSION);
    let (busy, closed) = (rig.session(&mut client), rig.session(&mut client));
    rig.until("quiet", |rig| rig.daemon.deadline().is_none());
    rig.send(&client, &ClientMessage::CloseSession { session_id: closed });
    rig.until("closed", |rig| rig.daemon.sessions.len() == 1);
    let end = rig.clock.now() + Duration::from_secs(3);
    let mut ready = 0;
    while rig.clock.now() < end {
        for _ in 0..4 {
            let bytes = Bytes::new(vec![b'x'; 32 * 1_024]);
            rig.send(&client, &ClientMessage::Input { session_id: busy, bytes });
        }
        rig.pass(Duration::from_millis(1));
        rig.daemon.turn();
        ready += u32::from(rig.daemon.sessions[&busy].is_ready());
        let _wait = rig.daemon.next_wait();
    }
    assert!(ready > 2_900, "the output paused: {ready}");
    assert_eq!(releases.0.load(Ordering::Relaxed), 1);
}

/// A reflow of a short history runs in the loop, and is a large operation too.
#[test]
fn an_inline_reflow_arms_the_release() {
    let mut rig = Rig::new();
    let mut client = rig.connect(PROTOCOL_VERSION);
    let id = rig.session(&mut client);
    rig.print(&client, id, &("yyyyyyyyyyyyyyyyyyy\r\n".repeat(900) + "END"), "END");
    rig.until("quiet", |rig| rig.daemon.deadline().is_none());
    rig.daemon.release = ReleaseTimer::default();
    let viewport = Viewport { cols: 10, rows: 5 };
    rig.send(&client, &ClientMessage::Resize { session_id: id, viewport });
    rig.until("resized", |rig| {
        let term = rig.daemon.sessions[&id].term.as_ref();
        term.is_some_and(|term| term.scrollback().len() > 1_500) && rig.daemon.deadline().is_none()
    });
    let _wait = rig.daemon.next_wait();
    assert!(rig.daemon.release.deadline().is_some());
}
