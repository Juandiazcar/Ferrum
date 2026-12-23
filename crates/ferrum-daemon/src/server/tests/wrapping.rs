//! The rows a client gets say which of them are soft-wrapped (protocol 1.4), so it joins the text
//! that goes on in the next row and never two separate full lines.

use std::collections::BTreeSet;

use ferrum_proto::RowBlock;

use super::*;

fn blocks(message: &DaemonMessage) -> Option<&RowBlock> {
    match message {
        DaemonMessage::Snapshot(snapshot) => Some(&snapshot.rows),
        DaemonMessage::Damage(damage) => Some(&damage.rows),
        DaemonMessage::Rows { rows, .. } | DaemonMessage::HistoryWindow { rows, .. } => Some(rows),
        _ => None,
    }
}

/// The text of every row `client` got since the last call, and whether it is soft-wrapped.
fn rows(client: &mut TestClient) -> BTreeSet<(String, bool)> {
    client.receive();
    let got = std::mem::take(&mut client.got);
    let rows = got.iter().filter_map(blocks).flat_map(RowBlock::rows).map(|row| {
        let (_, cells) = row.unwrap();
        let is_wrapped = cells.is_wrapped();
        (cells.map(|cell| cell.unwrap().text.to_owned()).collect(), is_wrapped)
    });
    rows.collect()
}

#[test]
fn soft_wrapped_rows_are_marked_for_a_1_4_client_only() {
    let mut rig = Rig::new();
    let mut client = rig.connect(PROTOCOL_VERSION);
    let session = rig.session(&mut client);
    let mut old = rig.connect(ProtocolVersion { major: 1, minor: 3 });
    rig.attach(&mut old, session);
    let _snapshots = (rows(&mut client), rows(&mut old));
    let (cols, full) = (usize::from(SCREEN.cols), "b".repeat(usize::from(SCREEN.cols)));
    let text = format!("{}\r\n{full}\r\nEND", "a".repeat(2 * cols + 1));
    rig.print(&client, session, &text, "END");
    let row = |text: &str, is_wrapped| (text.to_owned(), is_wrapped);
    let long = "a".repeat(cols);
    let marked = rows(&mut client);
    for expected in [row(&long, true), row("a", false), row(&full, false), row("END", false)] {
        assert!(marked.contains(&expected), "{expected:?} in {marked:?}");
    }
    let unmarked = rows(&mut old);
    assert!(unmarked.contains(&row(&long, false)));
    assert!(unmarked.iter().all(|(_, is_wrapped)| !is_wrapped), "{unmarked:?}");
    // The same rows from the history.
    rig.print(&client, session, "\r\n\r\n\r\n\r\n\r\nLAST", "LAST");
    let _screen = (rows(&mut client), rows(&mut old));
    for client in [&mut client, &mut old] {
        rig.send(client, &ClientMessage::Scroll { session_id: session, offset: 5 });
        rig.wait(client, "history", |m| matches!(m, DaemonMessage::HistoryWindow { .. }));
    }
    let history = rows(&mut client);
    assert!(history.contains(&row(&long, true)), "{history:?}");
    assert!(history.contains(&row(&full, false)), "{history:?}");
    let old_history = rows(&mut old);
    assert!(old_history.contains(&row(&long, false)), "{old_history:?}");
}
