//! Links in the terminal (`FR-TERM-016`): OSC 8 hyperlinks the program set (kept per row by the
//! grid), URLs found in the text, and file paths with `:line` or `:line:col`. The one under the
//! pointer is shown in the status bar (`docs/10` §3 item 6), underlined while Ctrl (Cmd on
//! macOS) is held (`docs/09` §5), and opened on Ctrl/Cmd+click; which schemes may open and how a
//! path opens is `ferrum-app`'s (the `terminal.url_schemes` and `terminal.editor_command`
//! settings). A URL or a path that goes on over soft-wrapped rows is one link on all of them; two
//! rows that are full lines of their own are never joined. The characters that cut a link out of the text are `terminal.link_characters`.

use ferrum_config::{LinkCharacters, LinkChars};
use ferrum_render::{Cell, CellText, CellWidth, Row, Rows};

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

/// A cell of the rows shown: its row and its column (in reading order).
pub type Place = (u16, u16);

/// A link in the rows shown, on one row or over several soft-wrapped ones.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Found {
    /// What it points at.
    pub link: Link,
    /// First cell.
    pub start: Place,
    /// Last cell.
    pub end: Place,
}

/// Rows that know which of them are soft-wrapped into the next one.
pub(crate) trait WrappedRows: Rows {
    /// Whether row `y` goes on in the next one with no line end.
    fn is_wrapped(&self, y: u16) -> bool;
}

/// Most rows a link written in the text goes over, so a lookup reads at most 65 rows whatever a
/// program prints: 2 560 characters in a pane of 80 columns. A longer one is no link.
const MAX_JOINED_ROWS: u16 = 32;

/// Buffers [`detect`] reuses, so looking under the pointer allocates nothing once they have
/// grown to the rows joined (only a link found is allocated), and the characters that cut a link out of
/// the text (`terminal.link_characters`).
#[derive(Debug, Default)]
pub(crate) struct Scratch {
    text: Vec<char>,
    cells: Vec<Place>,
    /// Whether the line of the text goes on before and after the rows read.
    goes_on: (bool, bool),
    word: String,
    pub(crate) chars: LinkCharacters,
}

/// The URL or `path:line[:col]` written at the cell `at`.
pub(crate) fn detect(rows: &impl WrappedRows, at: Place, scratch: &mut Scratch) -> Option<Found> {
    let (start, end) = word_at(rows, at, scratch)?;
    Some(Found { link: link(&scratch.word)?, start, end })
}

/// The link `word` is, if any.
fn link(word: &str) -> Option<Link> {
    url(word).or_else(|| file(word))
}

/// Whether [`detect`] would find `found` again at the cell `at`, compared in place (no
/// allocation): output that leaves the link alone keeps it hovered.
pub(crate) fn still(
    found: &Found,
    rows: &impl WrappedRows,
    at: Place,
    scratch: &mut Scratch,
) -> bool {
    if word_at(rows, at, scratch) != Some((found.start, found.end)) {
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

/// The word around the cell `at` that a link is looked for in, into `scratch.word`, with its first
/// and last cells.
fn word_at(rows: &impl WrappedRows, at: Place, scratch: &mut Scratch) -> Option<(Place, Place)> {
    join(rows, at.0, scratch);
    let index = scratch.cells.iter().rposition(|&cell| cell <= at)?;
    let (start, end) = trimmed(rows, bounds(index, scratch)?, scratch)?;
    (start..=end).contains(&at).then_some((start, end))
}

/// The last link written in a word that starts on row `limit.0` before the cell `limit` (*Open
/// link*).
pub(crate) fn last_before(
    rows: &impl WrappedRows,
    limit: Place,
    scratch: &mut Scratch,
) -> Option<Found> {
    join(rows, limit.0, scratch);
    let mut next = scratch.cells.iter().rposition(|&cell| cell < limit);
    while let Some(at) = next.filter(|&at| scratch.cells.get(at).is_some_and(|c| c.0 == limit.0)) {
        let Some((first, last)) = bounds(at, scratch) else {
            next = at.checked_sub(1);
            continue;
        };
        if let Some((start, end)) = trimmed(rows, (first, last), scratch)
            && (limit.0, 0) <= start
            && start < limit
            && let Some(link) = link(&scratch.word)
        {
            return Some(Found { link, start, end });
        }
        next = first.checked_sub(1); // on to the word before
    }
    None
}

/// The characters between two delimiters around the character `at` of the text; `None` when it is
/// a delimiter.
fn bounds(at: usize, scratch: &Scratch) -> Option<(usize, usize)> {
    let is_delimiter =
        |ch: &char| ch.is_whitespace() || scratch.chars.delimiters.get().contains(*ch);
    if scratch.text.get(at).is_none_or(is_delimiter) {
        return None;
    }
    let before = scratch.text.get(..at)?.iter().rposition(is_delimiter);
    let after = scratch.text.get(at..)?.iter().position(is_delimiter);
    let first = before.map_or(0, |before| before + 1);
    Some((first, after.map_or(scratch.text.len(), |after| at + after) - 1))
}

/// The word `first..=last` of the text without the punctuation around it, into `scratch.word`, with
/// its first and last cells. `None` for a word of punctuation, one over too many rows, and one that
/// goes on in rows not read or not shown: a part of a link would open another place.
fn trimmed(
    rows: &impl WrappedRows,
    (mut first, mut last): (usize, usize),
    scratch: &mut Scratch,
) -> Option<(Place, Place)> {
    let Scratch { text, cells, goes_on, word, chars } = scratch;
    let is_cut = (first == 0 && goes_on.0) || (last + 1 == text.len() && goes_on.1);
    if is_cut || cells.get(last)?.0 - cells.get(first)?.0 >= MAX_JOINED_ROWS {
        return None;
    }
    let in_set = |set: &LinkChars, i: usize| text.get(i).is_some_and(|&ch| set.get().contains(ch));
    while first < last && in_set(&chars.leading, first) {
        first += 1;
    }
    let mut unopened = Unopened::of(text.get(first..=last)?);
    while last > first && in_set(&chars.trailing, last) && unopened.trims(*text.get(last)?) {
        last -= 1;
    }
    word.clear();
    word.extend(text.get(first..=last)?);
    let (y, col) = *cells.get(last)?;
    let is_wide =
        |cells: &[Cell]| cells.get(usize::from(col)).map(|c| c.width) == Some(CellWidth::Wide);
    let wide = rows.row(y).is_some_and(|row| is_wide(row.cells));
    Some((*cells.get(first)?, (y, col.saturating_add(u16::from(wide)))))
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

/// The text of row `y` and of the rows soft-wrapped with it, at most [`MAX_JOINED_ROWS`] on each
/// side, into the scratch buffers.
fn join(rows: &impl WrappedRows, y: u16, scratch: &mut Scratch) {
    scratch.text.clear();
    scratch.cells.clear();
    // shortcut: whether the first row shown goes on from one above the view is not known, so a link
    // whose start is scrolled out is looked for in what is left; when the protocol tells it.
    let goes_on_from = |y: u16| y.checked_sub(1).filter(|&above| rows.is_wrapped(above));
    let mut first = y;
    while let Some(above) = goes_on_from(first).filter(|&above| y - above <= MAX_JOINED_ROWS) {
        first = above;
    }
    let mut at = first;
    let is_cut = loop {
        let Some(row) = rows.row(at) else { break at > first };
        row_text(&row, at, scratch);
        if !rows.is_wrapped(at) {
            break false;
        }
        if at >= y.saturating_add(MAX_JOINED_ROWS) {
            break true;
        }
        at = at.saturating_add(1);
    };
    scratch.goes_on = (goes_on_from(first).is_some(), is_cut);
}

/// Appends the characters of row `y` and each one's cell (the marks of a cluster share its cell, a
/// wide cell takes two columns).
// shortcut: a wide character that did not fit the end of its row leaves a blank there, which ends
// the link; when a daemon says which blanks those are.
fn row_text(row: &Row<'_>, y: u16, scratch: &mut Scratch) {
    let Scratch { text, cells, .. } = scratch;
    for (col, cell) in row.cells.iter().enumerate() {
        let col = u16::try_from(col).unwrap_or(u16::MAX);
        match cell.text {
            _ if cell.width == CellWidth::Spacer => continue,
            CellText::Empty | CellText::Image => text.push(' '),
            CellText::Char(ch) => text.push(ch),
            CellText::Cluster { start, len } => {
                let start = usize::try_from(start).unwrap_or(usize::MAX);
                let end = start.saturating_add(usize::try_from(len).unwrap_or(0));
                text.extend(row.clusters.get(start..end).unwrap_or(" ").chars());
            }
        }
        cells.resize(text.len(), (y, col));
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

#[cfg(test)]
mod tests;
