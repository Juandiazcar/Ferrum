//! Synchronized output (mode 2026, FR-TERM-007): a client sees whole updates only.

use super::*;

/// Asks for no frame until the update ends.
const BEGIN: &str = "\x1b[?2026h";
/// Ends the update.
const END: &str = "\x1b[?2026l";

/// The first row of each damage message since `from`.
fn frames(client: &TestClient, from: usize) -> Vec<String> {
    let blocks = client.got[from..].iter().filter_map(|m| match m {
        DaemonMessage::Damage(damage) => Some(&damage.rows),
        _ => None,
    });
    let first = blocks.map(|rows| {
        let (_, cells) = rows.rows().next().unwrap().unwrap();
        cells.map(|cell| cell.unwrap().text.to_owned()).collect()
    });
    first.collect()
}

#[test]
fn an_update_followed_by_another_is_shown_whole_and_alone() {
    let mut rig = Rig::new();
    let mut client = rig.connect(PROTOCOL_VERSION);
    let id = rig.session(&mut client);
    let from = client.got.len();
    // Each write ends one update and begins the next: the mode is set whenever a read ends.
    rig.print(&client, id, &format!("{BEGIN}\x1b[H\x1b[2Kframe-0"), "frame-0");
    client.receive();
    assert_eq!(frames(&client, from).len(), 0, "an open update was shown");
    for n in 1..30 {
        let seen = client.got.len();
        let text = format!("{END}{BEGIN}\x1b[H\x1b[2Kframe-{n}");
        rig.print(&client, id, &text, &format!("frame-{n}"));
        client.receive();
        let shown = frames(&client, seen);
        assert_eq!(shown, [format!("frame-{}", n - 1)], "{n}");
    }
}

#[test]
fn an_update_that_never_ends_is_shown_after_the_hold() {
    let mut rig = Rig::new();
    let mut client = rig.connect(PROTOCOL_VERSION);
    let id = rig.session(&mut client);
    let from = client.got.len();
    rig.print(&client, id, &format!("{BEGIN}stuck"), "stuck");
    client.receive();
    assert_eq!(frames(&client, from).len(), 0);
    rig.pass(rig.daemon.config.sync_hold());
    rig.turn();
    client.receive();
    assert!(frames(&client, from).concat().contains("stuck"));
}
