//! Matches in history and screen, across wraps and windows.

use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use ferrum_scrollback::{Scrollback, ScrollbackConfig};
use ferrum_vt::{Size, Terminal};

use super::*;
use crate::encode::Term;
use crate::session::sink::Sink;

fn term(text: &str, size: Size) -> Term {
    let config = ScrollbackConfig::default();
    let mut term = Terminal::new(size, Scrollback::new(config), Sink::default());
    term.parse(text.as_bytes());
    term
}

fn find(term: &Term, query: &str, options: SearchOptions) -> Found {
    let matcher = Matcher::new(query, options)
        .unwrap_or(Matcher::Literal(LiteralMatcher::new("\u{0}never", CaseMode::Sensitive)));
    search(&SearchInput::of(term), &matcher, &mut || false)
}

fn regex() -> SearchOptions {
    SearchOptions { is_regex: true, ..SearchOptions::default() }
}

#[test]
fn a_match_across_a_soft_wrap_is_found_in_history_and_screen() {
    // "abcdefghijKLM" wraps after 10 columns; the next lines push it into the history.
    let term = term("abcdefghijKLM\r\n1\r\n2\r\n3\r\n4", Size::new(10, 3));
    assert_eq!(term.scrollback().len(), 3, "both rows of the wrapped line and `1` are history");
    let found = find(&term, "ijkl", SearchOptions::default());
    let start = Point { line: -3, col: 8 };
    let end = Point { line: -2, col: 2 };
    assert_eq!(found.matches, [SearchMatch { start, end }]);
    let sensitive = SearchOptions { is_case_sensitive: true, ..SearchOptions::default() };
    assert_eq!(find(&term, "ijkl", sensitive).matches, []);
    let regex = SearchOptions { is_regex: true, ..SearchOptions::default() };
    assert_eq!(find(&term, "^[0-9]$", regex).matches.len(), 4, "history 1, screen 2, 3, 4");
    assert!(Matcher::new("(", regex).is_none(), "an invalid expression matches nothing");
}

/// Past the cap the matches nearest to the live screen are kept: a search starts there.
#[test]
fn the_newest_matches_are_kept() {
    let lines = MAX_LIST_ITEMS + 10;
    let text = (0..lines).fold(String::new(), |text, index| text + &format!("hit{index}\r\n"));
    let term = term(&text, Size::new(10, 3));
    let found = find(&term, "hit", SearchOptions::default());
    assert!(found.is_truncated);
    assert_eq!(found.matches.len(), MAX_LIST_ITEMS);
    let last = found.matches.back().map(|found| found.start);
    assert_eq!(last, Some(Point { line: 1, col: 0 }), "the last hit is on the screen");
    let one = find(&term, &format!("hit{}", lines - 1), SearchOptions::default());
    assert!(!one.is_truncated);
}

#[test]
fn the_alternate_screen_is_searched_alone() {
    let mut term = term("hit\r\na\r\nb\r\nc\r\n", Size::new(10, 3));
    term.parse(b"\x1b[?1049h\x1b[Hhit");
    let on_screen = [Point { line: 0, col: 0 }];
    let starts = |term: &Terminal<_>| {
        let found = find(term, "hit", SearchOptions::default());
        found.matches.iter().map(|found| found.start).collect::<Vec<_>>()
    };
    assert_eq!(starts(&term), on_screen);
    term.parse(b"\x1b[?1049l");
    assert_eq!(starts(&term), [Point { line: -2, col: 0 }]);
}

#[test]
fn a_case_insensitive_regex_folds_unicode() {
    let term = term("ÉCOLE straße\r\n", Size::new(20, 3));
    let regex = SearchOptions { is_regex: true, ..SearchOptions::default() };
    assert_eq!(find(&term, "école", regex).matches.len(), 1);
    assert_eq!(find(&term, "STRASSE|STRAẞE", regex).matches.len(), 1);
}

#[test]
fn a_line_longer_than_a_window_is_searched_in_bounded_windows() {
    use std::fmt::Write as _;
    // Fewer marks than the result cap, spread over every window edge.
    const MARK_EVERY: usize = 32;
    // One logical line of 3 windows' worth of text wrapped over many rows of 100 columns,
    // with a marker straddling every window edge region and one at the very end.
    let size = Size::new(100, 5);
    let mut text = String::new();
    let mut index = 0;
    while text.len() < 3 * WINDOW_BYTES {
        write!(text, "{index:07}-").unwrap_or_default();
        if index % MARK_EVERY == 0 {
            text.push('|');
        }
        index += 1;
    }
    text.push_str("NEEDLE\r\n");
    let term = term(&text, size);
    let found = find(&term, "0000042-", SearchOptions::default());
    assert_eq!(found.matches.len(), 1);
    let last = format!("{:07}-", index - 1);
    assert_eq!(find(&term, &last, SearchOptions::default()).matches.len(), 1);
    assert_eq!(find(&term, "needle", SearchOptions::default()).matches.len(), 1);
    let marks = find(&term, "|", SearchOptions::default());
    let expected = index.div_ceil(MARK_EVERY);
    assert_eq!(marks.matches.len(), expected, "no match lost or doubled at a window edge");
}

#[test]
fn assertions_see_the_text_before_a_window() {
    // Lines of `Zfoo` repeated over several windows: `foo` never starts a word and `Z` only
    // starts the line. Each padding moves the window edges by one byte, so some edge falls
    // right before an `f` or a `Z`.
    let regex = SearchOptions { is_regex: true, ..SearchOptions::default() };
    for padding in 0..4 {
        let mut text = "-".repeat(padding);
        while text.len() < 3 * WINDOW_BYTES {
            text.push_str("Zfoo");
        }
        text.push_str("\r\n");
        let term = term(&text, Size::new(100, 5));
        assert_eq!(find(&term, r"\bfoo", regex).matches, [], "padding {padding}");
        let starts = find(&term, "^Z", regex).matches.len();
        assert_eq!(starts, usize::from(padding == 0), "padding {padding}");
    }
}

/// Queries that are slow over one line that fills several windows, and the scalar it repeats.
fn slow_queries() -> Vec<(String, SearchOptions, &'static str)> {
    let regex = SearchOptions { is_regex: true, ..SearchOptions::default() };
    vec![
        (".*z|a".into(), regex, "a"),
        ("[ab]*a[ab]{400}c|a".into(), regex, "a"),
        (r"\w{8}z|a".into(), regex, "a"),
        (r"[é-ñ]*é[é-ñ]{300}c|ñ".into(), regex, "é"),
        ("(a?){500}(a?b?){500}c|b".into(), regex, "a"),
        ("(a?a?b?){2000}c".into(), regex, "a"),
        (format!("{}b", "a".repeat(100_000)), SearchOptions::default(), "a"),
        (format!("{}b", "a".repeat(2_000)), SearchOptions::default(), "é"),
    ]
}

#[test]
fn a_cancel_stops_a_search_inside_a_long_line() {
    /// Time a step may take in a debug build under load; the release times are in `PROGRESS.md`.
    const STOPS_IN: Duration = Duration::from_secs(1);
    for (query, options, text) in slow_queries() {
        let term = term(&text.repeat(240_000 / text.len()), Size::new(200, 5));
        let matcher = Matcher::new(&query, options).unwrap();
        let input = SearchInput::of(&term);
        let mut worst = Duration::ZERO;
        for after in [1, 30, 90] {
            let cancel = AtomicBool::new(false);
            std::thread::scope(|scope| {
                let search = scope.spawn(|| {
                    search(&input, &matcher, &mut || cancel.load(Ordering::Acquire));
                    Instant::now()
                });
                std::thread::sleep(Duration::from_millis(after));
                let asked = Instant::now();
                cancel.store(true, Ordering::Release);
                worst = worst.max(search.join().unwrap().saturating_duration_since(asked));
            });
        }
        assert!(worst < STOPS_IN, "{query:.24}: {worst:?}");
    }
}

/// An expression matched byte by byte finds what `regex` finds.
#[test]
fn matching_byte_by_byte_finds_the_same() {
    const TEXT: &str =
        "error: \u{e9}cole 12:34 timeout, foo_bar FOO Stra\u{df}e aab abb ba \u{f1}\u{f1}  end";
    for query in [
        "a|ab|abb",
        "abb|ab|a",
        "a*?b",
        "a*b*",
        "(a|ab)(b|bb)?",
        "a{2,3}?|b+",
        r"\bfoo\w*\b",
        r"\B\w",
        r"^e\w+|\w+$",
        r"\b",
        "$",
        "",
        "STRASSE|STRA\u{1e9e}E",
        "\u{f1}+",
        r"[^\w\s]",
        r"\d+(:\d+)?",
        "e.*t|r",
        "e.*?t",
        "(?-i)FOO",
        "(?s:.)$",
    ] {
        for is_case_sensitive in [false, true] {
            let options = SearchOptions { is_case_sensitive, ..regex() };
            let Some(Matcher::Regex { whole, stepped }) = Matcher::new(query, options) else {
                unreachable!("{query:?} is valid");
            };
            let mut scratch = stepped.scratch();
            for at in (0..=TEXT.len()).filter(|&at| TEXT.is_char_boundary(at)) {
                let small = whole.find_at(TEXT, at).map(|found| found.range());
                let large = stepped.find_at(TEXT, at, &mut scratch, &mut || false);
                assert_eq!(large, small, "{query:?} from {at}");
            }
        }
    }
}

/// Whatever its size, an expression loses no match within a window.
#[test]
fn a_long_match_is_found_at_every_position() {
    let letters = term(&"x".repeat(12_000), Size::new(200, 5));
    assert_eq!(find(&letters, "[a-z]{1500}", regex()).matches.len(), 8);
    for before in (0..8_000).step_by(100) {
        let line = "-".repeat(before) + "error" + &"-".repeat(400) + "timeout" + &"-".repeat(6_000);
        let term = term(&line, Size::new(200, 5));
        assert_eq!(find(&term, "error.{0,1000}timeout", regex()).matches.len(), 1, "{before}");
    }
}

/// A match across a window's edge is found whole and once, and the next one starts after it.
#[test]
fn a_match_across_a_window_edge_ends_before_the_next() {
    let letters = 3 * WINDOW_BYTES;
    let term = term(&"x".repeat(letters), Size::new(200, 5));
    for (query, length) in [("x{1000}", 1_000), ("[a-z]{1500}", 1_500)] {
        assert_eq!(find(&term, query, regex()).matches.len(), letters / length, "{query}");
    }
}
