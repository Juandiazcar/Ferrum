//! `Terminal::parse_step` stops where the daemon must act before the bytes that follow
//! (FR-TERM-007).

use ferrum_scrollback::{Scrollback, ScrollbackConfig};
use ferrum_vt::{NullSink, Pause, Size, Terminal};

fn terminal() -> Terminal<NullSink> {
    Terminal::new(Size::new(20, 3), Scrollback::new(ScrollbackConfig::default()), NullSink)
}

#[test]
fn the_end_of_an_update_stops_the_step() {
    let mut term = terminal();
    let first = b"\x1b[?2026hone\x1b[?2026l";
    let bytes = [first.as_slice(), b"\x1b[?2026h\rtwo"].concat();
    assert_eq!(term.parse_step(&bytes), (first.len(), Some(Pause::UpdateEnd)));
    assert!(term.dump().contains("one"));
    let rest = &bytes[first.len()..];
    assert_eq!(term.parse_step(rest), (rest.len(), None));
    assert!(term.dump().contains("two"));
}

#[test]
fn only_the_end_of_an_open_update_stops_the_step() {
    let mut term = terminal();
    for bytes in [b"\x1b[?2026lx".as_slice(), b"\x1b[?25l\x1b[?1049h\x1b[?1049lx"] {
        assert_eq!(term.parse_step(bytes), (bytes.len(), None));
    }
}

#[test]
fn parse_consumes_every_update() {
    let mut term = terminal();
    term.parse(b"\x1b[?2026ha\x1b[?2026l\x1b[?2026hb\x1b[?2026lc");
    assert!(term.dump().contains("abc"));
}
