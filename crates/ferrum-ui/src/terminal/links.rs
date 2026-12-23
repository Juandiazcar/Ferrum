//! Links in the terminal (`FR-TERM-016`): OSC 8 hyperlinks the program set (kept per row by the
//! grid), URLs found in the text, and file paths with `:line` or `:line:col`. The one under the
//! pointer is shown in the status bar (`docs/10` §3 item 6), underlined while Ctrl (Cmd on
//! macOS) is held (`docs/09` §5), and opened on Ctrl/Cmd+click; which schemes may open and how a
//! path opens is `ferrum-app`'s (the `terminal.url_schemes` and `terminal.editor_command`
//! settings). The characters that cut a link out of the text are `terminal.link_characters`.

use ferrum_config::{LinkCharacters, LinkChars};
use ferrum_render::{Cell, CellText, CellWidth, Row, Rows, Underline};

/// What a link points at.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum Link {
    /// A URL (an OSC 8 hyperlink or one found in the text).
    Url(String),
    /// A file path found in the text with a line and, maybe, a column.
    File {
        /// The path as written (relative to the session's directory unless absolute).
        path: String,
        /// The line.
        line: u32,
        /// The column.
        col: Option<u32>,
    },
}

impl Link {
    /// The text the status bar shows for it.
    pub fn target(&self) -> String {
        match self {
            Self::Url(url) => url.clone(),
            Self::File { path, line, col: Some(col) } => format!("{path}:{line}:{col}"),
            Self::File { path, line, col: None } => format!("{path}:{line}"),
        }
    }
}

/// A link on one row: its first and last columns.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Found {
    /// What it points at.
    pub link: Link,
    /// First column.
    pub start: u16,
    /// Last column.
    pub end: u16,
}

/// Buffers [`detect`] reuses, so looking under the pointer allocates nothing once they have
/// grown to a row (only a link found is allocated), and the characters that cut a link out of
/// the text (`terminal.link_characters`).
#[derive(Debug, Default)]
pub(crate) struct Scratch {
    text: Vec<char>,
    cols: Vec<u16>,
    word: String,
    pub(crate) chars: LinkCharacters,
}

/// The URL or `path:line[:col]` written at column `col` of `row`.
pub(crate) fn detect(row: &Row<'_>, col: u16, scratch: &mut Scratch) -> Option<Found> {
    let (start, end) = word_at(row, col, scratch)?;
    Some(Found { link: link(&scratch.word)?, start, end })
}

/// The link `word` is, if any.
fn link(word: &str) -> Option<Link> {
    url(word).or_else(|| file(word))
}

/// Whether [`detect`] would find `found` again at column `col` of `row`, compared in place
/// (no allocation): output that leaves the link alone keeps it hovered.
pub(crate) fn still(found: &Found, row: &Row<'_>, col: u16, scratch: &mut Scratch) -> bool {
    if word_at(row, col, scratch) != Some((found.start, found.end)) {
        return false;
    }
    let word = scratch.word.as_str();
    match &found.link {
        Link::Url(url) => is_url(word) && url == word,
        Link::File { path, line, col } => {
            !is_url(word) && file_parts(word) == Some((path.as_str(), *line, *col))
        }
    }
}

/// The word around column `col` of `row` that a link is looked for in, into `scratch.word`,
/// with its first and last columns.
fn word_at(row: &Row<'_>, col: u16, scratch: &mut Scratch) -> Option<(u16, u16)> {
    row_text(row, scratch);
    let at = scratch.cols.iter().rposition(|&c| c <= col)?;
    word_around(row, at, scratch)
}

/// [`word_at`] for the character `at` of the row's text, already in the scratch buffers.
fn word_around(row: &Row<'_>, at: usize, scratch: &mut Scratch) -> Option<(u16, u16)> {
    let Scratch { text, cols, word, chars } = scratch;
    let in_set = |set: &LinkChars, i: usize| text.get(i).is_some_and(|&ch| set.get().contains(ch));
    let is_delimiter =
        |i: usize| text.get(i).is_none_or(|&ch| ch.is_whitespace()) || in_set(&chars.delimiters, i);
    if is_delimiter(at) {
        return None;
    }
    let mut first = at;
    while first > 0 && !is_delimiter(first - 1) {
        first -= 1;
    }
    let mut last = at;
    while !is_delimiter(last + 1) {
        last += 1;
    }
    while first < last && in_set(&chars.leading, first) {
        first += 1;
    }
    let mut unopened = Unopened::of(text.get(first..=last)?);
    while last > first && in_set(&chars.trailing, last) && unopened.trims(*text.get(last)?) {
        last -= 1;
    }
    if at < first || at > last {
        return None;
    }
    word.clear();
    word.extend(text.get(first..=last)?);
    let end = *cols.get(last)?;
    let wide = row.cells.get(usize::from(end)).is_some_and(|cell| cell.width == CellWidth::Wide);
    Some((*cols.get(first)?, end.saturating_add(u16::from(wide))))
}

/// The bracket pairs a URL may hold.
const BRACKETS: [(char, char); 3] = [('(', ')'), ('[', ']'), ('{', '}')];

/// For each of [`BRACKETS`], how many more a word closes than it opens: a closing bracket at the
/// end of `https://x/a_(b)` is the URL's, one more is the text's around it.
struct Unopened([usize; BRACKETS.len()]);

impl Unopened {
    fn of(word: &[char]) -> Self {
        let count = |bracket| word.iter().filter(|&&ch| ch == bracket).count();
        Self(BRACKETS.map(|(open, close)| count(close).saturating_sub(count(open))))
    }

    /// Whether `ch`, a trailing character, is cut off: not a bracket opened in the word.
    fn trims(&mut self, ch: char) -> bool {
        let pair = BRACKETS.iter().zip(&mut self.0).find(|((_, close), _)| *close == ch);
        let Some((_, unopened)) = pair else { return true };
        let trims = *unopened > 0;
        *unopened = unopened.saturating_sub(1);
        trims
    }
}

/// The characters of `row` and the column of each one's cell (the marks of a cluster share its
/// column, a wide cell takes two), into the scratch buffers.
fn row_text(row: &Row<'_>, scratch: &mut Scratch) {
    let Scratch { text, cols, .. } = scratch;
    text.clear();
    cols.clear();
    for (col, cell) in row.cells.iter().enumerate() {
        let col = u16::try_from(col).unwrap_or(u16::MAX);
        match cell.text {
            _ if cell.width == CellWidth::Spacer => continue,
            CellText::Empty => text.push(' '),
            CellText::Char(ch) => text.push(ch),
            CellText::Cluster { start, len } => {
                let start = usize::try_from(start).unwrap_or(usize::MAX);
                let end = start.saturating_add(usize::try_from(len).unwrap_or(0));
                text.extend(row.clusters.get(start..end).unwrap_or(" ").chars());
            }
        }
        cols.resize(text.len(), col);
    }
}

/// Whether `word` is a URL: a scheme (a letter, then letters, digits, `+`, `-` or `.`) and
/// `://`, or `mailto:`, each with something after it.
fn is_url(word: &str) -> bool {
    if let Some(rest) = word.strip_prefix("mailto:") {
        return !rest.is_empty();
    }
    let Some((scheme, rest)) = word.split_once("://") else { return false };
    let mut chars = scheme.chars();
    chars.next().is_some_and(|ch| ch.is_ascii_alphabetic())
        && chars.all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '+' | '-' | '.'))
        && !rest.is_empty()
}

/// `word` as a URL link.
fn url(word: &str) -> Option<Link> {
    is_url(word).then(|| Link::Url(word.to_owned()))
}

/// `word` as `path:line` or `path:line:col` (`FR-TERM-016`), a trailing `:` allowed.
fn file_parts(word: &str) -> Option<(&str, u32, Option<u32>)> {
    let word = word.strip_suffix(':').unwrap_or(word);
    let number = |s: &str| s.bytes().all(|b| b.is_ascii_digit()).then(|| s.parse::<u32>().ok())?;
    let (head, last) = word.rsplit_once(':')?;
    let last = number(last)?;
    let (path, line, col) = match head.rsplit_once(':').and_then(|(p, l)| Some((p, number(l)?))) {
        Some((path, line)) => (path, line, Some(last)),
        None => (head, last, None),
    };
    (!is_no_file(path)).then_some((path, line, col))
}

/// Whether `path` is what stands before the last numbers of a time, an address or a local port
/// (`12:30:45`, `127.0.0.1:80`, `localhost:8080`), or nothing.
fn is_no_file(path: &str) -> bool {
    let numeric = |ch: char| ch.is_ascii_digit() || matches!(ch, '.' | ':' | '-' | 'T' | '[' | ']');
    path.chars().all(numeric) || path.eq_ignore_ascii_case("localhost")
}

/// `word` as a file link.
fn file(word: &str) -> Option<Link> {
    let (path, line, col) = file_parts(word)?;
    Some(Link::File { path: path.to_owned(), line, col })
}

/// Rows with the link under the pointer underlined on one row (Ctrl/Cmd held, `docs/09` §5),
/// written into a copy of that row so the painter's row hashes repaint it as it changes.
pub(crate) struct LinkRows<'a, R: Rows + ?Sized> {
    inner: &'a R,
    row: Option<u16>,
    cells: &'a [Cell],
    clusters: &'a str,
}

impl<'a, R: Rows + ?Sized> LinkRows<'a, R> {
    /// `inner` with columns `start..=end` of row `y` underlined, when `underlined` is some.
    pub(crate) fn new(
        inner: &'a R,
        underlined: Option<(u16, u16, u16)>,
        scratch: &'a mut Vec<Cell>,
    ) -> Self {
        let Some((y, start, end)) = underlined else {
            return Self { inner, row: None, cells: &[], clusters: "" };
        };
        let Some(base) = inner.row(y) else {
            return Self { inner, row: None, cells: &[], clusters: "" };
        };
        scratch.clear();
        scratch.extend_from_slice(base.cells);
        let (start, end) = (usize::from(start), usize::from(end));
        for cell in scratch.iter_mut().skip(start).take(end.saturating_sub(start) + 1) {
            cell.underline = Underline::Single;
            cell.underline_color = cell.fg;
        }
        Self { inner, row: Some(y), cells: scratch, clusters: base.clusters }
    }
}

impl<R: Rows + ?Sized> Rows for LinkRows<'_, R> {
    fn row(&self, y: u16) -> Option<Row<'_>> {
        if Some(y) == self.row {
            return Some(Row { cells: self.cells, clusters: self.clusters });
        }
        self.inner.row(y)
    }
}

#[cfg(test)]
mod tests {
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

    fn found(text: &str, col: u16) -> Option<Found> {
        let cells = row(text);
        detect(&Row { cells: &cells, clusters: "" }, col, &mut Scratch::default())
    }

    #[test]
    fn urls_are_found_without_surrounding_punctuation() {
        let line = "see (https://example.test/a?b=1). or";
        let hit = found(line, 10).unwrap();
        assert_eq!(hit.link, Link::Url("https://example.test/a?b=1".into()));
        assert_eq!((hit.start, hit.end), (5, 30));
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
        assert_eq!((hit.link, hit.start, hit.end), (expected, 7, 22));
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
        let hit = detect(&Row { cells: &cells, clusters: "" }, 5, &mut scratch).unwrap();
        assert_eq!(hit.link, Link::Url("https://x.test/a>b".into()), "`>` is no delimiter now");
    }

    #[test]
    fn a_link_is_still_there_until_its_text_changes() {
        let mut scratch = Scratch::default();
        let before = row("go https://x.test/a now");
        let hit = detect(&Row { cells: &before, clusters: "" }, 6, &mut scratch).unwrap();
        assert!(still(&hit, &Row { cells: &before, clusters: "" }, 10, &mut scratch));
        let changed = row("go https://x.test/b now");
        assert!(!still(&hit, &Row { cells: &changed, clusters: "" }, 10, &mut scratch));
        let file = row("at src/a.rs:3 x");
        let hit = detect(&Row { cells: &file, clusters: "" }, 4, &mut scratch).unwrap();
        assert!(still(&hit, &Row { cells: &file, clusters: "" }, 4, &mut scratch));
        let moved = row("at  src/a.rs:3 x");
        assert!(!still(&hit, &Row { cells: &moved, clusters: "" }, 5, &mut scratch), "moved");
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
        let hit = detect(&Row { cells: &cells, clusters: "" }, 6, &mut Scratch::default()).unwrap();
        assert_eq!((hit.start, hit.end), (3, 16));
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
        for text in
            ["12:30:45", "2026-12-22T12:30:45", "localhost:8080", "127.0.0.1:80", "[::1]:80"]
        {
            assert_eq!(found(text, 4), None, "{text}");
        }
        for text in ["Makefile:12", "./12:3", "~/x.rs:3", r"C:\a.rs:4"] {
            assert!(matches!(found(text, 1).unwrap().link, Link::File { .. }), "{text}");
        }
    }

    #[test]
    fn combining_marks_stay_in_the_link() {
        let mut cells = row("https://x.test/e/a");
        let text = "e\u{301}";
        cells[15].text = CellText::Cluster { start: 0, len: 3 };
        let row = Row { cells: &cells, clusters: text };
        let hit = detect(&row, 15, &mut Scratch::default()).unwrap();
        assert_eq!(hit.link, Link::Url("https://x.test/e\u{301}/a".into()));
        assert_eq!((hit.start, hit.end), (0, 17), "a mark takes no column");
        assert!(still(&hit, &row, 17, &mut Scratch::default()));
    }

    #[test]
    fn a_final_wide_character_is_covered_whole() {
        let mut cells = row("https://x.test/漢");
        cells[15].width = CellWidth::Wide;
        cells.push(Cell { width: CellWidth::Spacer, ..cells[0] });
        let hit = detect(&Row { cells: &cells, clusters: "" }, 3, &mut Scratch::default()).unwrap();
        assert_eq!((hit.start, hit.end), (0, 16), "both cells of it are underlined");
    }
}
