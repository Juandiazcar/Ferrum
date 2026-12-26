//! History that cannot be written to disk (`docs/02` §10 "oldest lines are dropped; user notified
//! once").

use ferrum_config::SpillThresholdLines;

use super::faults::Faults;
use super::*;
use crate::server::tests::restarting::{events, restart};

/// A daemon without a client whose disk is full, and its session.
fn full_disk() -> (Rig, SessionId) {
    let mut rig = Rig::new();
    let _faults = Faults::into_rig(&mut rig);
    let performance = &mut rig.daemon.config.settings.performance;
    performance.spill_threshold_lines = SpillThresholdLines::new(1_024).unwrap();
    let mut client = rig.connect(PROTOCOL_VERSION);
    let session = rig.session(&mut client);
    rig.daemon.clients.clear();
    (rig, session)
}

/// Prints more than stays in memory.
fn fill(rig: &mut Rig, client: &TestClient, session: SessionId) {
    let lines = format!("{}filled", "line\r\n".repeat(4_000));
    rig.print(client, session, &lines, "filled");
}

/// How often `client` was told.
fn times_told(rig: &mut Rig, client: &mut TestClient) -> usize {
    rig.turn();
    client.receive();
    events(client, |event| matches!(event, SessionEvent::SpillDisabled).then_some(())).len()
}

#[test]
fn the_clients_there_are_told_once_and_later_ones_are_not() {
    let (mut rig, session) = full_disk();
    let mut client = rig.connect(PROTOCOL_VERSION);
    for _ in 0..2 {
        fill(&mut rig, &client, session);
        assert_eq!(times_told(&mut rig, &mut client), 1);
    }
    let mut late = rig.connect(PROTOCOL_VERSION);
    assert_eq!(times_told(&mut rig, &mut late), 0);
}

/// Nobody was there but a client too old to know: the next one is told, also when the program was
/// started again meanwhile, which keeps the history.
#[test]
fn the_next_client_is_told_when_none_was_there() {
    for is_restarted in [false, true] {
        let (mut rig, session) = full_disk();
        let mut old = rig.connect(ProtocolVersion { minor: 0, ..PROTOCOL_VERSION });
        fill(&mut rig, &old, session);
        if is_restarted {
            restart(&mut rig, &mut old, session);
        }
        for expected in [1, 0] {
            let mut client = rig.connect(PROTOCOL_VERSION);
            assert_eq!(times_told(&mut rig, &mut client), expected, "restarted: {is_restarted}");
        }
        assert_eq!(times_told(&mut rig, &mut old), 0);
    }
}
