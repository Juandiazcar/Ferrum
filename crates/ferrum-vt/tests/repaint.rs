//! A resize answered by the PTY's repaint of the visible rows (`ConPTY`, `docs/11` §4 item 3,
//! Q-48): every line printed before the resize is in the history or on the screen exactly once,
//! wherever the repaint's viewport sits.

#![allow(clippy::unwrap_used, reason = "test code: a failed expectation is a failed test")]

use ferrum_scrollback::{LineCursor, Scrollback, ScrollbackConfig};
use ferrum_vt::{DEFAULT_IMAGE_BYTES, ImageRoom, NullSink, Size, Terminal};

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

/// One pixel, kept as image 1.
const PIXEL: &str = "\x1b_Ga=t,i=1,q=2,s=1,v=1;AAAA/w==\x1b\\";

/// `LINE0`..`LINE39`, each of at least `width` columns and with a place of image 1, whose stacking
/// order is the number of the line.
fn printed_with_images(size: Size, width: usize) -> Terminal<NullSink> {
    let config = ScrollbackConfig::new(1_000, 1_000).unwrap_or_default();
    let mut term = Terminal::new(size, Scrollback::new(config), NullSink);
    term.set_image_room(&ImageRoom::new(DEFAULT_IMAGE_BYTES));
    term.parse(PIXEL.as_bytes());
    for index in 0..LINES {
        let place = format!("\x1b_Ga=p,i=1,q=2,C=1,z={index}\x1b\\");
        term.parse(format!("{place}{:.<width$}\r\n", format!("LINE{index}")).as_bytes());
    }
    term
}

/// The number of the line where `LINE<index>` starts.
fn line_of(term: &Terminal<NullSink>, index: i32) -> u64 {
    let name = format!("LINE{index}");
    let is_it = |text: &str| text.split('.').next().unwrap().trim_end() == name;
    let history = term.scrollback();
    let mut cursor = LineCursor::new();
    let mut stored = (0..history.len())
        .map(|at| history.read_line(at, &mut cursor).unwrap().unwrap().text.clone());
    if let Some(at) = stored.position(|text| is_it(&text)) {
        return history.dropped_lines() + at as u64;
    }
    let row = |y: usize| -> String {
        term.grid().row(y).unwrap().cells().iter().map(ferrum_vt::Cell::scalar).collect()
    };
    term.screen_line((0..term.grid().lines()).find(|&y| is_it(&row(y))).unwrap())
}

fn assert_images_with_their_text(term: &Terminal<NullSink>, what: &str) {
    assert_eq!(term.image_placements().len(), LINES, "{what}");
    for place in term.image_placements() {
        assert_eq!(place.line, line_of(term, place.z), "{what}: the image of LINE{}", place.z);
    }
}

#[test]
fn images_stay_with_their_text_wherever_the_repaint_starts() {
    let size = Size::new(COLS, TALL);
    let short = usize::from(SHORT);
    let mut higher = viewport(short + 1, 0);
    higher.pop();
    let repaints = [
        ("the same rows", viewport(short, 0)),
        ("a lower viewport", viewport(short, 1)),
        ("a higher viewport", higher),
        ("a taller viewport", viewport(usize::from(TALL), 0)),
    ];
    for (what, rows) in &repaints {
        let mut term = printed_with_images(size, 0);
        shrink_with(&mut term, rows);
        assert_images_with_their_text(&term, what);
        term.parse("\r\nmore".repeat(20).as_bytes());
        assert_images_with_their_text(&term, what);
    }
    // The repaint never came: the next resize sends the rows to the history.
    let mut term = printed_with_images(size, 0);
    term.expect_repaint();
    term.resize(Size::new(COLS, SHORT)).unwrap();
    term.parse(b"\r\n\r\n");
    term.expect_repaint();
    term.resize(size).unwrap();
    assert_images_with_their_text(&term, "no repaint");
}

/// Few lines were ever printed: the rows held back are the first there are.
#[test]
fn images_on_the_first_lines_survive_a_repaint() {
    let mut term = printed_with_images(Size::new(COLS, 50), 0);
    term.expect_repaint();
    term.resize(Size::new(COLS, TALL)).unwrap();
    term.parse(&repaint(&viewport(usize::from(TALL), 0), usize::from(TALL) - 1));
    assert_images_with_their_text(&term, "a screen that was not full");
}

#[test]
fn images_stay_with_their_text_when_the_width_changes_before_the_repaint() {
    for wide in [30, 70] {
        let mut term = printed_with_images(Size::new(COLS, TALL), wide);
        term.expect_repaint();
        term.resize(Size::new(COLS, SHORT)).unwrap();
        term.expect_repaint();
        term.resize(Size::new(COLS / 2, SHORT)).unwrap();
        assert_images_with_their_text(&term, "narrower");
        term.expect_repaint();
        term.resize(Size::new(COLS, SHORT)).unwrap();
        assert_images_with_their_text(&term, "wide again");
    }
}

#[test]
fn images_stay_with_their_text_when_a_reflow_goes_on_before_the_repaint() {
    let mut term = printed_with_images(Size::new(COLS, TALL), 70);
    term.resize_until(Size::new(COLS / 2, TALL), &mut || true).unwrap();
    term.expect_repaint();
    term.resize(Size::new(COLS / 2, SHORT)).unwrap();
    term.reflow_until(&mut || false).unwrap();
    term.expect_repaint();
    assert_images_with_their_text(&term, "resumed");
}

/// An image that a program shows between the resize and its repaint.
#[test]
fn an_image_shown_before_the_repaint_stays_with_its_text() {
    let mut term = printed_with_images(Size::new(COLS, TALL), 0);
    term.expect_repaint();
    term.resize(Size::new(COLS, SHORT)).unwrap();
    term.parse(b"\x1b_Ga=p,i=1,q=2,C=1,z=40\x1b\\LINE40\r\n");
    let mut rows = viewport(usize::from(SHORT), 1);
    rows[usize::from(SHORT) - 2] = "LINE40".to_owned();
    term.parse(&repaint(&rows, rows.len() - 1));
    let place = term.image_placements().last().unwrap();
    assert_eq!((place.z, place.line), (40, line_of(&term, 40)));
}

#[test]
fn images_of_the_alternate_screen_stay_on_their_rows_when_a_repaint_never_comes() {
    let row = |term: &Terminal<NullSink>| term.image_placements()[0].line - term.screen_line(0);
    for size in [Size::new(COLS, TALL), Size::new(COLS / 2, SHORT)] {
        for is_expected in [true, false] {
            let mut term = printed_with_images(Size::new(COLS, TALL), 0);
            term.expect_repaint();
            term.resize(Size::new(COLS, SHORT)).unwrap();
            term.parse(b"\x1b[?1049h\x1b[3;1H\x1b_Ga=p,i=1,q=2,C=1\x1b\\");
            assert_eq!(row(&term), 2);
            if is_expected {
                term.expect_repaint();
            }
            term.resize(size).unwrap();
            assert_eq!(row(&term), 2, "{size:?}");
            term.parse(b"\x1b[?1049l");
            term.expect_repaint();
            assert_images_with_their_text(&term, "back on the primary screen");
        }
    }
}
