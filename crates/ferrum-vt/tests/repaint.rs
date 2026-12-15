//! A resize answered by the PTY's repaint of the visible rows (`ConPTY`, `docs/11` §4 item 3,
//! Q-48): every line printed before the resize is in the history or on the screen exactly once,
//! wherever the repaint's viewport sits.

#![allow(clippy::unwrap_used, reason = "test code: a failed expectation is a failed test")]

use ferrum_scrollback::{Scrollback, ScrollbackConfig};
use ferrum_vt::{NullSink, Size, Terminal};

const COLS: u16 = 80;
const TALL: u16 = 30;
const SHORT: u16 = 12;
/// Lines printed before the resize, more than the tall screen holds.
const LINES: usize = 40;
/// Lines a program prints after the repaint: many screens' worth.
const LATER_LINES: usize = 200;

fn terminal() -> Terminal<NullSink> {
    let config = ScrollbackConfig::new(1_000, 1_000).unwrap_or_default();
    Terminal::new(Size::new(COLS, TALL), Scrollback::new(config), NullSink)
}

/// `LINE0`..`LINE39`, then the cursor on an empty prompt row.
fn printed() -> Terminal<NullSink> {
    let mut term = terminal();
    for index in 0..LINES {
        term.parse(format!("LINE{index}\r\n").as_bytes());
    }
    term
}

/// The repaint `ConPTY` sends: the cursor hidden, home, each row cleared to its end, the cursor
/// placed and shown.
fn repaint(rows: &[String], cursor_row: usize) -> Vec<u8> {
    let body = rows.iter().map(|row| format!("{row}\x1b[K")).collect::<Vec<_>>().join("\r\n");
    format!("\x1b[?25l\x1b[H{body}\x1b[{};1H\x1b[?25h", cursor_row + 1).into_bytes()
}

/// The rows a viewport of `rows` rows ending `below` rows under the prompt shows (0: the prompt
/// is its last row).
fn viewport(rows: usize, below: usize) -> Vec<String> {
    let last = LINES + below; // the prompt is row LINES
    (last + 1 - rows..=last)
        .map(|index| if index < LINES { format!("LINE{index}") } else { String::new() })
        .collect()
}

fn assert_each_line_once(term: &Terminal<NullSink>) {
    let text = term.logical_text();
    for index in 0..LINES {
        let line = format!("LINE{index}");
        let count = text.lines().filter(|row| row.trim_end() == line).count();
        assert_eq!(count, 1, "{line} appears {count} times:\n{text}");
    }
}

fn shrink_with(term: &mut Terminal<NullSink>, rows: &[String]) {
    term.expect_repaint();
    term.resize(Size::new(COLS, SHORT)).unwrap();
    term.parse(&repaint(rows, rows.len() - 1));
}

#[test]
fn a_repaint_of_the_same_viewport_changes_nothing() {
    let mut term = printed();
    shrink_with(&mut term, &viewport(usize::from(SHORT), 0));
    assert_each_line_once(&term);
    assert_eq!(term.scrollback().len(), LINES + 1 - usize::from(SHORT));
}

#[test]
fn output_crossing_the_resize_before_its_repaint_loses_no_row() {
    let mut term = printed();
    term.expect_repaint();
    term.resize(Size::new(COLS, SHORT)).unwrap();
    term.parse(b"\r\n"); // the program's output crossed the resize: one more row
    let rows = viewport(usize::from(SHORT), 1);
    term.parse(&repaint(&rows, rows.len() - 1));
    assert_each_line_once(&term);
}

#[test]
fn a_repaint_whose_viewport_starts_lower_than_the_screen_loses_no_row() {
    let mut term = printed();
    // The repaint's top row is the screen's second row: the first one is overwritten.
    shrink_with(&mut term, &viewport(usize::from(SHORT), 1));
    assert_each_line_once(&term);
}

#[test]
fn a_repaint_whose_viewport_starts_higher_than_the_screen_stores_no_row_twice() {
    let mut term = printed();
    let mut rows = viewport(usize::from(SHORT) + 1, 0);
    rows.pop(); // the repaint's top row already left the screen at the resize
    shrink_with(&mut term, &rows);
    assert_each_line_once(&term);
}

#[test]
fn a_repaint_taller_than_the_screen_stores_no_row_twice() {
    let mut term = printed();
    shrink_with(&mut term, &viewport(usize::from(TALL), 0)); // painted for the old height
    assert_each_line_once(&term);
}

#[test]
fn without_a_repaint_output_still_reaches_the_history_in_order() {
    let mut term = printed();
    term.expect_repaint();
    term.resize(Size::new(COLS, SHORT)).unwrap();
    for index in LINES..LINES * 2 {
        term.parse(format!("LINE{index}\r\n").as_bytes());
    }
    let text = term.logical_text();
    let lines: Vec<&str> = text.lines().map(str::trim_end).filter(|l| !l.is_empty()).collect();
    let expected: Vec<String> = (0..LINES * 2).map(|index| format!("LINE{index}")).collect();
    assert_eq!(lines, expected);
}

#[test]
fn a_repaint_of_other_content_keeps_the_plain_resize() {
    let mut term = printed();
    let rows: Vec<String> = (0..usize::from(SHORT)).map(|index| format!("OTHER{index}")).collect();
    shrink_with(&mut term, &rows);
    assert_eq!(term.scrollback().len(), LINES + 1 - usize::from(SHORT), "as a plain resize");
}

#[test]
fn a_home_with_the_cursor_shown_is_not_a_repaint() {
    let mut term = printed();
    term.expect_repaint();
    term.resize(Size::new(COLS, SHORT)).unwrap();
    term.parse(b"\x1b[H\x1b[2J"); // `clear`: the cursor stays visible
    term.parse(b"\x1b[?25l\x1b[?25h");
    for index in LINES..LINES + usize::from(SHORT) * 3 {
        term.parse(format!("LINE{index}\r\n").as_bytes());
    }
    let text = term.logical_text();
    assert!(text.contains("LINE0\n"), "the held rows reached the history:\n{text}");
}

/// The repaint `ConPTY` sends while the program keeps the cursor hidden: no `CSI ?25h`, and
/// with `place` the cursor placed at the end.
fn hidden_repaint(rows: &[String], place: Placement) -> Vec<u8> {
    let body = rows.iter().map(|row| format!("{row}\x1b[K")).collect::<Vec<_>>().join("\r\n");
    let end = match place {
        Placement::Placed => format!("\x1b[{};1H", rows.len()),
        Placement::None => String::new(),
    };
    format!("\x1b[?25l\x1b[H{body}{end}").into_bytes()
}

/// Whether the hidden-cursor repaint ends by placing the cursor.
#[derive(Clone, Copy)]
enum Placement {
    Placed,
    None,
}

/// A program with the cursor hidden (a progress bar, a spinner): the repaint never shows it, then
/// the program prints many lines. Every line is in the history or on the screen once.
fn assert_hidden_cursor_output_kept(place: Placement) {
    let mut term = printed();
    term.parse(b"\x1b[?25l");
    term.expect_repaint();
    term.resize(Size::new(COLS, SHORT)).unwrap();
    term.parse(&hidden_repaint(&viewport(usize::from(SHORT), 0), place));
    for index in 0..LATER_LINES {
        term.parse(format!("LATER{index}\r\n").as_bytes());
    }
    assert_each_line_once(&term);
    let text = term.logical_text();
    for index in 0..LATER_LINES {
        let line = format!("LATER{index}");
        let count = text.lines().filter(|row| row.trim_end() == line).count();
        assert_eq!(count, 1, "{line} appears {count} times");
    }
}

#[test]
fn output_after_a_repaint_that_never_shows_the_cursor_is_kept() {
    assert_hidden_cursor_output_kept(Placement::None);
}

#[test]
fn output_after_a_repaint_that_places_the_hidden_cursor_is_kept() {
    assert_hidden_cursor_output_kept(Placement::Placed);
}

#[test]
fn a_taller_repaint_that_never_shows_the_cursor_loses_nothing() {
    let mut term = printed();
    term.parse(b"\x1b[?25l");
    term.expect_repaint();
    term.resize(Size::new(COLS, SHORT)).unwrap();
    term.parse(&hidden_repaint(&viewport(usize::from(TALL), 0), Placement::None));
    for index in 0..LATER_LINES {
        term.parse(format!("LATER{index}\r\n").as_bytes());
    }
    assert_each_line_once(&term);
    assert!(term.logical_text().contains("LATER0\n"), "the program's lines are kept");
}
