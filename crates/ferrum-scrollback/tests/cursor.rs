//! One [`LineCursor`] for several histories, as the daemon has for all its sessions.

#![allow(clippy::expect_used, reason = "test helpers fail loudly")]

use ferrum_scrollback::{
    ChunkSealer, HOT_CHUNK_LINES, LineCursor, LineFlags, LineRef, Scrollback, ScrollbackConfig,
};

/// A history of five full chunks, sealed, of lines that say `name` and their number.
fn history(name: &str) -> Scrollback {
    let mut store = Scrollback::new(ScrollbackConfig::default());
    for number in 0..HOT_CHUNK_LINES * 5 {
        let text = format!("{name} {number}");
        let line = LineRef { flags: LineFlags::NONE, text: &text, runs: &[] };
        store.push_line(&line).expect("push");
    }
    let mut sealer = ChunkSealer::new();
    while let Some(pending) = store.take_pending() {
        store.install(sealer.seal(pending).expect("seal")).expect("install");
    }
    store
}

/// Lines of the history of one session never show in another one.
#[test]
fn a_cursor_never_mixes_two_histories() {
    let (one, two) = (history("one"), history("two"));
    let mut cursor = LineCursor::new();
    for index in [0, HOT_CHUNK_LINES, 1, HOT_CHUNK_LINES + 1] {
        for (name, store) in [("one", &one), ("two", &two)] {
            let line = store.read_line(index, &mut cursor).expect("read").expect("line");
            assert_eq!(line.text, format!("{name} {index}"));
        }
    }
}
