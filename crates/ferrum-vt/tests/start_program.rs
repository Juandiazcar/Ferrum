//! A program that starts on what another one left (`Terminal::start_program`, `FR-SESS-006`): the
//! screen and history stay, nothing else the last one set does.

use ferrum_scrollback::{Scrollback, ScrollbackConfig};
use ferrum_vt::{
    DEFAULT_IMAGE_BYTES, Event, EventSink, ImageRoom, KeyboardFlags, Mode, Size, Terminal,
};

struct Quiet;

impl EventSink for Quiet {
    fn event(&mut self, _: Event<'_>) {}
}

fn terminal() -> Terminal<Quiet> {
    Terminal::new(Size::new(20, 4), Scrollback::new(ScrollbackConfig::default()), Quiet)
}

/// Every mode that differs from a new terminal's, on.
const MODES: &str = "\x1b[4;20h\x1b[?1;5;6;12;40;80;1003;1004;1006;1007;2004;2026h\x1b=\x1b[?7;25l";

#[test]
fn nothing_the_last_program_set_is_left() {
    let mut term = terminal();
    term.parse(b"\x1b[?3h"); // clears the screen, so it goes first
    term.parse(MODES.as_bytes());
    term.parse(
        b"\x1b]4;1;rgb:12/34/56\x07\x1b]10;#111111\x07\x1b]11;#222222\x07\x1b]12;#333333\x07",
    );
    term.parse(b"\x1b[3g\x1b[3 q\x1b[>5u\x1b[2;3r\x1b(0\x1b[1;31m\x1b7");
    let defaults = Mode::default();
    let unset = Mode::all() - term.modes();
    let other = Mode::MOUSE_TRACKING | Mode::ALT_SCREEN; // one level of the mouse at a time
    assert_eq!(unset - other, defaults, "this test sets every mode");
    term.start_program();
    assert_eq!(term.modes(), defaults);
    assert_eq!(format!("{:?}", term.palette()), format!("{:?}", terminal().palette()));
    assert_eq!((term.cursor_style(), term.keyboard_flags()), (None, KeyboardFlags::empty()));
    // Tabs, character set, colors, margins and the saved cursor, as in a new terminal.
    let probe = b"\x1b[H\tq\r\n\x1b[1;1H\x1b8q\x1b[4;1H\n";
    let mut fresh = terminal();
    fresh.start_program();
    term.parse(probe);
    fresh.parse(probe);
    assert_eq!(term.dump(), fresh.dump());
}

#[test]
fn the_screen_stays_and_the_program_begins_a_row() {
    let mut term = terminal();
    term.parse(b"kept\r\npart\x1b[?1049h\x1b[>1uvim\x1b]2;unfinished");
    term.start_program();
    term.parse(b"new");
    let dump = term.dump();
    let rows = ["|kept ", "|part ", "|new "].map(|text| dump.find(text));
    assert!(rows.iter().all(Option::is_some) && rows.is_sorted(), "{dump}");
    assert_eq!(term.cursor().y, 2);
    term.parse(b"\r\n");
    term.start_program();
    assert_eq!(term.cursor().y, 3, "at the start of a row already");
    term.parse(b"\x1b[?1049h");
    assert!(term.keyboard_flags().is_empty(), "the other screen's keyboard modes too");
}

/// An image sent in pieces and the character `REP` repeats are the last program's too.
#[test]
fn neither_its_unfinished_image_nor_its_last_character_goes_on() {
    let mut term = terminal();
    term.set_image_room(&ImageRoom::new(DEFAULT_IMAGE_BYTES));
    term.parse(b"\x1b_Ga=T,f=24,s=2,v=2,i=1,m=1;AAAA\x1b\\");
    assert!(term.image_progress().is_some());
    term.start_program();
    assert_eq!(term.image_progress(), None);
    term.parse(b"x");
    term.start_program();
    let before = term.dump();
    term.parse(b"\x1b[3b");
    assert_eq!(term.dump(), before);
}
