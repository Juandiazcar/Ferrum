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
