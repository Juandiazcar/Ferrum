//! Prompt marks through scrolling, eviction, spilling, reflow and the alternate screen.

use ferrum_scrollback::{ChunkSealer, Scrollback, ScrollbackConfig};
use ferrum_vt::{NullSink, Size};

use super::*;

/// History lines of the small terminals: less than the tests print, so lines are evicted.
const KEPT: usize = 1_000;
/// The RAM threshold of the scrollback's settings, above what the tests print.
const IN_RAM: usize = 50_000;
const PROMPT: &str = "\x1b]133;A\x07$ \x1b]133;B\x07";

type Term = Terminal<NullSink>;

fn term_with(kept: usize) -> Term {
    let config = ScrollbackConfig::new(kept, IN_RAM).unwrap();
    Terminal::new(Size::new(20, 5), Scrollback::new(config), NullSink)
}

/// Runs `count` commands of two output lines each.
fn commands(term: &mut Term, count: usize) {
    for index in 0..count {
        term.parse(format!("{PROMPT}cmd{index}\r\nout\r\nout\r\n").as_bytes());
    }
    term.parse(PROMPT.as_bytes());
}

fn list(term: &Term, line: u64) -> PromptList {
    prompts(&PromptInput::of(term), line, &AtomicBool::new(false)).unwrap()
}

#[test]
fn prompts_are_listed_in_history_and_screen_with_their_neighbors() {
    let mut term = term_with(KEPT);
    commands(&mut term, 4);
    let found = list(&term, 6);
    assert_eq!(found.lines, [0, 3, 6, 9, 12]);
    assert_eq!((found.previous, found.next), (Some(3), Some(9)), "never the line itself");
    assert_eq!(found.first_line, 0);
    assert_eq!(list(&term, 0).previous, None);
    assert_eq!(list(&term, u64::MAX).next, None);
}

#[test]
fn evicted_prompts_go_and_the_others_keep_their_lines() {
    let mut term = term_with(KEPT);
    commands(&mut term, KEPT);
    let first = term.scrollback().dropped_lines();
    assert!(first > 0, "lines were evicted");
    let found = list(&term, first);
    assert_eq!(found.first_line, first);
    let expected: Vec<u64> =
        (0..=u64::try_from(KEPT).unwrap()).map(|n| n * 3).filter(|line| *line >= first).collect();
    assert_eq!(found.lines, expected);
}

#[test]
fn sealed_chunks_keep_their_prompts() {
    let mut term = term_with(10_000);
    commands(&mut term, 900);
    let before = list(&term, 1_000);
    let mut sealer = ChunkSealer::new();
    let mut chunks = 0;
    while let Some(chunk) = term.take_pending_chunk() {
        term.install_sealed_chunk(sealer.seal(chunk).unwrap()).unwrap();
        chunks += 1;
    }
    assert!(chunks > 0);
    assert_eq!(list(&term, 1_000), before);
}

#[test]
fn a_reflow_keeps_one_mark_per_prompt() {
    let mut term = term_with(KEPT);
    for index in 0..20 {
        term.parse(format!("{PROMPT}a long command {index:04}\r\nout\r\n").as_bytes());
    }
    let count = list(&term, 0).lines.len();
    assert_eq!(count, 20);
    term.resize(Size::new(9, 5)).unwrap();
    assert_eq!(list(&term, 0).lines.len(), count, "the wrapped rows of a prompt have no mark");
    term.resize(Size::new(40, 5)).unwrap();
    assert_eq!(list(&term, 0).lines.len(), count);
}

#[test]
fn the_alternate_screen_has_no_prompts() {
    let mut term = term_with(KEPT);
    commands(&mut term, 4);
    let on_history = u64::try_from(term.scrollback().len()).unwrap();
    term.parse(b"\x1b[?1049h\x1b[H\x1b]133;A\x07x\r\n\x1b]133;A\x07y");
    let found = list(&term, 0);
    assert!(found.lines.iter().all(|line| *line < on_history), "{found:?}");
    term.parse(b"\x1b[?1049l");
    assert_eq!(list(&term, 0).lines, [0, 3, 6, 9, 12], "back on the main screen");
}

/// A program that prints nothing but marks changes one bit of one line, and one with a mark on
/// every line gets an even sample.
#[test]
fn a_flood_of_marks_is_harmless() {
    let mut term = term_with(KEPT);
    term.parse("\x1b]133;A\x07".repeat(10_000).as_bytes());
    assert_eq!(list(&term, 5).lines, [0]);
    let mut term = term_with(10_000);
    let lines = MAX_LIST_ITEMS * 3;
    term.parse("\x1b]133;A\x07$\r\n".repeat(lines).as_bytes());
    let found = list(&term, 2_001);
    assert!((MAX_LIST_ITEMS / 2..=MAX_LIST_ITEMS).contains(&found.lines.len()));
    let step = found.lines[1] - found.lines[0];
    assert!(found.lines.windows(2).all(|pair| pair[1] - pair[0] == step), "evenly spread");
    assert_eq!((found.previous, found.next), (Some(2_000), Some(2_002)), "neighbors are exact");
}

#[test]
fn a_cancelled_listing_stops() {
    let mut term = term_with(KEPT);
    commands(&mut term, 4);
    assert_eq!(prompts(&PromptInput::of(&term), 0, &AtomicBool::new(true)), None);
}
