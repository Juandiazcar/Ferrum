//! Links cut out of the text of one row and of soft-wrapped ones.

use ferrum_render::Rgb;

use super::*;

fn row(text: &str) -> Vec<Cell> {
    text.chars()
        .map(|ch| Cell {
            text: CellText::Char(ch),
            ..Cell::blank(Rgb::new(255, 255, 255), Rgb::BLACK)
        })
        .collect()
}

/// Rows of cells, each soft-wrapped into the next one or not, with one string of clusters.
struct Lines(Vec<(Vec<Cell>, bool)>, &'static str);

impl Rows for Lines {
    fn row(&self, y: u16) -> Option<Row<'_>> {
        Some(Row { cells: &self.0.get(usize::from(y))?.0, clusters: self.1 })
    }
}

impl WrappedRows for Lines {
    fn is_wrapped(&self, y: u16) -> bool {
        self.0.get(usize::from(y)).is_some_and(|row| row.1)
    }
}

fn one(cells: Vec<Cell>) -> Lines {
    Lines(vec![(cells, false)], "")
}

/// `text` soft-wrapped at `cols` columns.
fn wrapped(text: &str, cols: usize) -> Lines {
    let cells = row(text);
    let mut rows: Vec<_> = cells.chunks(cols).map(|row| (row.to_vec(), true)).collect();
    rows.last_mut().unwrap().1 = false;
    Lines(rows, "")
}

fn found(text: &str, col: u16) -> Option<Found> {
    detect(&one(row(text)), (0, col), &mut Scratch::default())
}

#[test]
fn urls_are_found_without_surrounding_punctuation() {
    let line = "see (https://example.test/a?b=1). or";
    let hit = found(line, 10).unwrap();
    assert_eq!(hit.link, Link::Url("https://example.test/a?b=1".into()));
    assert_eq!((hit.start, hit.end), ((0, 5), (0, 30)));
    assert_eq!(found(line, 1), None, "a word that is no link");
    assert_eq!(found(line, 3), None, "a space");
    let mail = found("mail mailto:me@example.test now", 8).unwrap();
    assert_eq!(mail.link, Link::Url("mailto:me@example.test".into()));
    assert_eq!(found("9x://a", 2), None, "a scheme starts with a letter");
}

#[test]
fn paths_need_a_line_and_may_have_a_column() {
    let hit = found("error: src/main.rs:12:5: oops", 10).unwrap();
    let expected = Link::File { path: "src/main.rs".into(), line: 12, col: Some(5) };
    assert_eq!((hit.link, hit.start, hit.end), (expected, (0, 7), (0, 22)));
    let line_only = found("at /a b/x.py:7", 8).unwrap();
    assert_eq!(line_only.link, Link::File { path: "b/x.py".into(), line: 7, col: None });
    assert_eq!(found("at src/main.rs now", 5), None, "no line, no link");
    assert_eq!(found(":12", 1), None, "no path");
    assert_eq!(Link::File { path: "a".into(), line: 1, col: Some(2) }.target(), "a:1:2");
}

#[test]
fn the_link_characters_are_the_setting() {
    let line = "<https://x.test/a>";
    assert_eq!(found(line, 3).unwrap().link, Link::Url("https://x.test/a".into()));
    let mut chars = LinkCharacters::default();
    chars.delimiters = "|".to_owned().try_into().unwrap();
    let cells = row("a|https://x.test/a>b");
    let mut scratch = Scratch { chars, ..Scratch::default() };
    let hit = detect(&one(cells.clone()), (0, 5), &mut scratch).unwrap();
    assert_eq!(hit.link, Link::Url("https://x.test/a>b".into()), "`>` is no delimiter now");
}

#[test]
fn a_link_is_still_there_until_its_text_changes() {
    let mut scratch = Scratch::default();
    let before = row("go https://x.test/a now");
    let hit = detect(&one(before.clone()), (0, 6), &mut scratch).unwrap();
    assert!(still(&hit, &one(before.clone()), (0, 10), &mut scratch));
    let changed = row("go https://x.test/b now");
    assert!(!still(&hit, &one(changed.clone()), (0, 10), &mut scratch));
    let file = row("at src/a.rs:3 x");
    let hit = detect(&one(file.clone()), (0, 4), &mut scratch).unwrap();
    assert!(still(&hit, &one(file.clone()), (0, 4), &mut scratch));
    let moved = row("at  src/a.rs:3 x");
    assert!(!still(&hit, &one(moved.clone()), (0, 5), &mut scratch), "moved");
}

#[test]
fn wide_characters_keep_their_columns() {
    let mut cells = row("漢 https://x.test");
    cells.insert(
        1,
        Cell { width: CellWidth::Spacer, ..Cell::blank(Rgb::new(255, 255, 255), Rgb::BLACK) },
    );
    if let Some(first) = cells.first_mut() {
        first.width = CellWidth::Wide;
    }
    let hit = detect(&one(cells.clone()), (0, 6), &mut Scratch::default()).unwrap();
    assert_eq!((hit.start, hit.end), ((0, 3), (0, 16)));
}

/// Finding 19: a bracket opened inside the URL belongs to it; one around it does not.
#[test]
fn a_closing_bracket_stays_when_the_url_opened_it() {
    let link = |text| found(text, 8).map(|hit| hit.link.target());
    let wiki = "https://w.test/A_(b)";
    assert_eq!(link(wiki).as_deref(), Some(wiki));
    assert_eq!(link("(https://w.test/A_(b)).").as_deref(), Some(wiki));
    assert_eq!(link("[https://w.test/a]").as_deref(), Some("https://w.test/a"));
    assert_eq!(link("https://w.test/a[1]).").as_deref(), Some("https://w.test/a[1]"));
}

#[test]
fn times_and_host_ports_are_no_files() {
    for text in ["12:30:45", "2026-12-22T12:30:45", "localhost:8080", "127.0.0.1:80", "[::1]:80"] {
        assert_eq!(found(text, 4), None, "{text}");
    }
    for text in ["Makefile:12", "./12:3", "~/x.rs:3", r"C:\a.rs:4"] {
        assert!(matches!(found(text, 1).unwrap().link, Link::File { .. }), "{text}");
    }
}

/// Finding 8: a URL soft-wrapped over rows is one link on all of them.
#[test]
fn a_wrapped_url_is_one_link_on_every_row() {
    let url = format!("https://x.test/{}", "a".repeat(30));
    let rows = wrapped(&format!("go ({url}), src/a.rs:7 end"), 20);
    let mut scratch = Scratch::default();
    let expected = Found { link: Link::Url(url), start: (0, 4), end: (2, 8) };
    for at in [(0, 4), (0, 19), (1, 0), (1, 10), (2, 8)] {
        assert_eq!(detect(&rows, at, &mut scratch).as_ref(), Some(&expected), "{at:?}");
        assert!(still(&expected, &rows, at, &mut scratch));
    }
    assert_eq!(detect(&rows, (2, 9), &mut scratch), None, "the bracket around it");
    // *Open link* finds each one on the row it starts on.
    let file = last_before(&rows, (2, 20), &mut scratch).unwrap();
    assert_eq!((file.link.target().as_str(), file.start), ("src/a.rs:7", (2, 12)));
    assert_eq!(last_before(&rows, file.start, &mut scratch), None, "it starts further up");
    assert_eq!(last_before(&rows, (0, 20), &mut scratch), Some(expected));
}

/// Two full lines are never one: only the daemon knows which rows are soft-wrapped.
#[test]
fn full_lines_are_not_joined() {
    let mut rows = wrapped(&"https://x.test/aaaaa".repeat(2), 20);
    rows.0[0].1 = false;
    for y in [0, 1] {
        let hit = detect(&rows, (y, 3), &mut Scratch::default()).unwrap();
        assert_eq!((hit.start, hit.end), ((y, 0), (y, 19)));
    }
}

/// The rows joined are bounded, and a link not read whole is no link: its part would open
/// another place.
#[test]
fn a_link_over_too_many_rows_or_out_of_view_is_none() {
    let mut scratch = Scratch::default();
    let url = |rows: usize| format!("https://x.test/{}", "a".repeat(rows * 20 - 15));
    let most = wrapped(&format!("{} end", url(32)), 20);
    for y in [0, 15, 31] {
        let hit = detect(&most, (y, 0), &mut scratch).unwrap();
        assert_eq!((hit.start, hit.end), ((0, 0), (31, 19)), "from row {y}");
    }
    let longer = wrapped(&format!("{} end", url(33)), 20);
    for y in [0, 15, 32] {
        assert_eq!(detect(&longer, (y, 0), &mut scratch), None, "from row {y}");
    }
    assert_eq!(last_before(&wrapped(&url(500), 20), (99, 20), &mut scratch), None);
    assert!(scratch.text.len() <= 65 * 20, "{}", scratch.text.len());
    let mut below = wrapped(&url(2), 20);
    below.0[1].1 = true; // goes on under the last row shown
    assert_eq!(detect(&below, (0, 0), &mut scratch), None);
}

#[test]
fn combining_marks_stay_in_the_link() {
    let mut cells = row("https://x.test/e/a");
    let text = "e\u{301}";
    cells[15].text = CellText::Cluster { start: 0, len: 3 };
    let row = Lines(vec![(cells, false)], text);
    let hit = detect(&row, (0, 15), &mut Scratch::default()).unwrap();
    assert_eq!(hit.link, Link::Url("https://x.test/e\u{301}/a".into()));
    assert_eq!((hit.start, hit.end), ((0, 0), (0, 17)), "a mark takes no column");
    assert!(still(&hit, &row, (0, 17), &mut Scratch::default()));
}

#[test]
fn a_final_wide_character_is_covered_whole() {
    let mut cells = row("https://x.test/漢");
    cells[15].width = CellWidth::Wide;
    cells.push(Cell { width: CellWidth::Spacer, ..cells[0] });
    let hit = detect(&one(cells.clone()), (0, 3), &mut Scratch::default()).unwrap();
    assert_eq!((hit.start, hit.end), ((0, 0), (0, 16)), "both cells of it are underlined");
}
