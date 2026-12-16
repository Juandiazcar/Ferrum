//! Links in the terminal (`FR-TERM-016`): OSC 8 hyperlinks the program set (kept per row by the
//! grid), URLs found in the text, and file paths with `:line` or `:line:col`. The one under the
//! pointer is shown in the status bar (`docs/10` §3 item 6), underlined while Ctrl (Cmd on
//! macOS) is held (`docs/09` §5), and opened on Ctrl/Cmd+click; which schemes may open and how a
//! path opens is `ferrum-app`'s (the `terminal.url_schemes` and `terminal.editor_command`
//! settings).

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

/// Characters that end a word a link is looked for in.
const DELIMITERS: [char; 7] = ['"', '\'', '<', '>', '`', '|', '\u{a0}'];
/// Characters trimmed from the end of a found word (sentence punctuation, closing brackets).
const TRAILING: [char; 9] = ['.', ',', ';', ':', '!', '?', ')', ']', '}'];
/// Characters trimmed from the start of a found word.
const LEADING: [char; 3] = ['(', '[', '{'];

/// Buffers [`detect`] reuses, so looking under the pointer allocates nothing once they have
/// grown to a row (only a link found is allocated).
#[derive(Debug, Default)]
pub(crate) struct Scratch {
    text: Vec<char>,
    cols: Vec<u16>,
    word: String,
}

/// The URL or `path:line[:col]` written at column `col` of `row`.
pub(crate) fn detect(row: &Row<'_>, col: u16, scratch: &mut Scratch) -> Option<Found> {
    row_text(row, scratch);
    let Scratch { text, cols, word } = scratch;
    let at = cols.iter().rposition(|&c| c <= col)?;
    let is_delimiter =
        |i: usize| text.get(i).is_none_or(|&ch| ch.is_whitespace() || DELIMITERS.contains(&ch));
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
    while first < last && text.get(first).is_some_and(|ch| LEADING.contains(ch)) {
        first += 1;
    }
    while last > first && text.get(last).is_some_and(|ch| TRAILING.contains(ch)) {
        last -= 1;
    }
    if at < first || at > last {
        return None;
    }
    word.clear();
    word.extend(text.get(first..=last)?);
    let link = url(word).or_else(|| file(word))?;
    Some(Found { link, start: *cols.get(first)?, end: *cols.get(last)? })
}

/// The characters of `row` and the column each starts at (wide cells take two columns), into
/// the scratch buffers.
fn row_text(row: &Row<'_>, scratch: &mut Scratch) {
    let Scratch { text, cols, .. } = scratch;
    text.clear();
    cols.clear();
    for (col, cell) in row.cells.iter().enumerate() {
        let col = u16::try_from(col).unwrap_or(u16::MAX);
        let ch = match cell.text {
            _ if cell.width == CellWidth::Spacer => continue,
            CellText::Empty => ' ',
            CellText::Char(ch) => ch,
            CellText::Cluster { start, len } => {
                let start = usize::try_from(start).unwrap_or(usize::MAX);
                let end = start.saturating_add(usize::try_from(len).unwrap_or(0));
                let cluster = row.clusters.get(start..end).unwrap_or(" ");
                cluster.chars().next().unwrap_or(' ')
            }
        };
        text.push(ch);
        cols.push(col);
    }
}

/// `word` as a URL: a scheme (a letter, then letters, digits, `+`, `-` or `.`) and `://`, or
/// `mailto:`.
fn url(word: &str) -> Option<Link> {
    if let Some(rest) = word.strip_prefix("mailto:") {
        return (!rest.is_empty()).then(|| Link::Url(word.to_owned()));
    }
    let (scheme, rest) = word.split_once("://")?;
    let mut chars = scheme.chars();
    let valid = chars.next().is_some_and(|ch| ch.is_ascii_alphabetic())
        && chars.all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '+' | '-' | '.'));
    (valid && !rest.is_empty()).then(|| Link::Url(word.to_owned()))
}

/// `word` as `path:line` or `path:line:col` (`FR-TERM-016`), a trailing `:` allowed.
fn file(word: &str) -> Option<Link> {
    let word = word.strip_suffix(':').unwrap_or(word);
    let number = |s: &str| s.bytes().all(|b| b.is_ascii_digit()).then(|| s.parse::<u32>().ok())?;
    let (head, last) = word.rsplit_once(':')?;
    let last = number(last)?;
    let (path, line, col) = match head.rsplit_once(':').and_then(|(p, l)| Some((p, number(l)?))) {
        Some((path, line)) => (path, line, Some(last)),
        None => (head, last, None),
    };
    (!path.is_empty()).then(|| Link::File { path: path.to_owned(), line, col })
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
}
