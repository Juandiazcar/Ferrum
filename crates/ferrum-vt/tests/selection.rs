//! Selection logic on a live terminal (FR-TERM-014).

use ferrum_scrollback::{Scrollback, ScrollbackConfig};
use ferrum_vt::{NullSink, Point, Selection, SelectionKind, Size, Terminal};

fn terminal(cols: u16, rows: u16) -> Terminal<NullSink> {
    let config = ScrollbackConfig::default();
    Terminal::new(Size::new(cols, rows), Scrollback::new(config), NullSink)
}

/// The default `terminal.word_characters` (`ferrum-config`).
const WORD_CHARS: &str = "-_.~/:@";

fn point(term: &Terminal<NullSink>, y: usize, col: usize) -> Point {
    Point { line: term.screen_line(y), col }
}

#[test]
fn a_double_click_selects_the_word_or_the_separators_under_it() {
    let mut term = terminal(30, 4);
    term.parse(b"git commit -m \"fix: it\"");
    let word = term.select_word(point(&term, 0, 5), WORD_CHARS);
    assert_eq!(term.selection_text(&word), "commit");
    let gap = term.select_word(point(&term, 0, 10), WORD_CHARS);
    assert_eq!(term.selection_text(&gap), "");
    let path = term.select_word(point(&term, 0, 20), WORD_CHARS);
    assert_eq!(term.selection_text(&path), "it");
}

#[test]
fn the_word_characters_decide_what_a_double_click_takes() {
    let mut term = terminal(40, 2);
    term.parse(b"see /usr/lib/x.so and a-b");
    let path = term.select_word(point(&term, 0, 10), WORD_CHARS);
    assert_eq!(term.selection_text(&path), "/usr/lib/x.so");
    let narrow = term.select_word(point(&term, 0, 10), "");
    assert_eq!(term.selection_text(&narrow), "lib");
    let dash = term.select_word(point(&term, 0, 23), "-");
    assert_eq!(term.selection_text(&dash), "a-b");
}

#[test]
fn a_copy_is_cut_at_the_cap_on_a_character_boundary() {
    let mut term = terminal(10, 3);
    term.parse("ab漢字\r\nsecond".as_bytes());
    let all = Selection::between(SelectionKind::Simple, point(&term, 0, 0), point(&term, 1, 9));
    let whole = term.selection_text_within(&all, usize::MAX);
    assert_eq!((whole.text.as_str(), whole.is_truncated), ("ab漢字\nsecond", false));
    let cut = term.selection_text_within(&all, 4);
    assert_eq!((cut.text.as_str(), cut.is_truncated), ("ab", true), "漢 is 3 bytes");
    let exact = term.selection_text_within(&all, 8);
    assert_eq!((exact.text.as_str(), exact.is_truncated), ("ab漢字", true));
}

#[test]
fn wide_characters_are_selected_from_either_of_their_columns() {
    let mut term = terminal(20, 2);
    term.parse("ab 漢字 cd".as_bytes());
    for col in [3, 4, 5, 6] {
        let word = term.select_word(point(&term, 0, col), WORD_CHARS);
        assert_eq!(term.selection_text(&word), "漢字", "column {col}");
    }
}

#[test]
fn a_triple_click_selects_the_whole_wrapped_line_and_copy_joins_it_without_a_newline() {
    let mut term = terminal(10, 5);
    term.parse(b"abcdefghijklmnopqrstuvwxy\r\nsecond");
    let line = term.select_logical_line(point(&term, 1, 3));
    assert_eq!(line.kind(), SelectionKind::Line);
    assert_eq!(term.selection_text(&line), "abcdefghijklmnopqrstuvwxy");
}

#[test]
fn copy_spans_the_history_and_the_screen_and_survives_scrolling() {
    let mut term = terminal(10, 3);
    term.parse(b"one\r\ntwo\r\nthree");
    let start = point(&term, 0, 0);
    let end = point(&term, 2, 4);
    let selection = Selection::between(SelectionKind::Simple, start, end);
    assert_eq!(term.selection_text(&selection), "one\ntwo\nthree");
    term.parse(b"\r\nfour\r\nfive");
    assert!(term.scrollback().len() >= 2);
    assert_eq!(term.selection_text(&selection), "one\ntwo\nthree");
}

#[test]
fn a_block_selection_copies_a_rectangle_row_by_row() {
    let mut term = terminal(10, 3);
    term.parse(b"abcdef\r\nghijkl\r\nmnopqr");
    let selection =
        Selection::between(SelectionKind::Block, point(&term, 0, 1), point(&term, 2, 3));
    assert_eq!(term.selection_text(&selection), "bcd\nhij\nnop");
}

#[test]
fn positions_outside_the_text_select_nothing_and_never_panic() {
    let mut term = terminal(10, 3);
    term.parse(b"abc");
    let far = Point { line: u64::MAX, col: usize::MAX };
    assert_eq!(term.selection_text(&term.select_word(far, WORD_CHARS)), "");
    let gone = Selection::between(
        SelectionKind::Simple,
        Point { line: 0, col: 0 },
        Point { line: 3, col: 99 },
    );
    assert_eq!(
        term.selection_text(&gone),
        "abc

"
    );
    assert_eq!(term.selection_text(&term.select_logical_line(far)).len(), 0);
}

#[test]
fn a_selection_naming_nonexistent_lines_is_clamped_and_returns() {
    let mut term = terminal(10, 3);
    term.parse(b"one\r\ntwo");
    let everything = Selection::between(
        SelectionKind::Simple,
        Point { line: 0, col: 0 },
        Point { line: u64::MAX, col: 9 },
    );
    assert_eq!(term.selection_text(&everything), "one\ntwo\n");
    let word = term.select_word(Point { line: u64::MAX, col: 0 }, WORD_CHARS);
    assert_eq!(term.selection_text(&word), "");
}

/// A spill store that counts the records written and read through its readers.
#[derive(Debug)]
struct CountingStore {
    inner: ferrum_scrollback::MemorySpill,
    appended: std::sync::Arc<std::sync::atomic::AtomicUsize>,
    reads: std::sync::Arc<std::sync::atomic::AtomicUsize>,
}

#[derive(Debug)]
struct CountingReader {
    inner: Box<dyn ferrum_scrollback::SpillReader>,
    reads: std::sync::Arc<std::sync::atomic::AtomicUsize>,
}

impl ferrum_scrollback::SpillReader for CountingReader {
    fn read(
        &self,
        handle: ferrum_scrollback::SpillHandle,
        out: &mut Vec<u8>,
    ) -> Result<(), ferrum_scrollback::SpillError> {
        self.reads.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        self.inner.read(handle, out)
    }
}

impl ferrum_scrollback::SpillStore for CountingStore {
    fn append(
        &mut self,
        record: &[u8],
    ) -> Result<ferrum_scrollback::SpillHandle, ferrum_scrollback::SpillError> {
        self.appended.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        self.inner.append(record)
    }

    fn read(
        &self,
        handle: ferrum_scrollback::SpillHandle,
        out: &mut Vec<u8>,
    ) -> Result<(), ferrum_scrollback::SpillError> {
        self.inner.read(handle, out)
    }

    fn discard_oldest(&mut self) -> Result<(), ferrum_scrollback::SpillError> {
        self.inner.discard_oldest()
    }

    fn live_bytes(&self) -> u64 {
        self.inner.live_bytes()
    }

    fn capacity_bytes(&self) -> u64 {
        self.inner.capacity_bytes()
    }

    fn reader(&self) -> Option<Box<dyn ferrum_scrollback::SpillReader>> {
        let inner = self.inner.reader()?;
        Some(Box::new(CountingReader { inner, reads: std::sync::Arc::clone(&self.reads) }))
    }
}

/// A-04: a copy over a long spilled history reads each spilled chunk once (one cursor for the
/// whole copy), from a source taken off the terminal, as the daemon's worker does.
#[test]
fn a_copy_of_a_spilled_history_reads_each_chunk_once() {
    let (reads, appended) = (std::sync::Arc::default(), std::sync::Arc::default());
    let store = CountingStore {
        inner: ferrum_scrollback::MemorySpill::new(64 << 20),
        appended: std::sync::Arc::clone(&appended),
        reads: std::sync::Arc::clone(&reads),
    };
    let config = ScrollbackConfig::new(10_000, 1_024).unwrap();
    let scrollback = Scrollback::with_spill(config, Box::new(store));
    let mut term = Terminal::new(Size::new(20, 4), scrollback, NullSink);
    for n in 0..6_000 {
        term.parse(format!("row {n:05}\r\n").as_bytes());
    }
    let source = term.copy_source();
    let first = Point { line: 0, col: 0 };
    let all = Selection::between(SelectionKind::Simple, first, point(&term, 3, 19));
    let copied = source.text_within(&all, usize::MAX);
    let rows: Vec<&str> = copied.text.lines().filter(|line| line.starts_with("row ")).collect();
    assert_eq!(rows.len(), 6_000, "every row is copied");
    let reads = reads.load(std::sync::atomic::Ordering::Relaxed);
    let spilled = appended.load(std::sync::atomic::Ordering::Relaxed);
    assert!(spilled > 1, "the history was spilled in {spilled} chunks");
    assert_eq!(reads, spilled, "each spilled chunk is read once for {} lines", rows.len());
}
