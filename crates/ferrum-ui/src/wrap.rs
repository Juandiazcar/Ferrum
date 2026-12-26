//! Lines of chrome text in more rows than one, for what may not be cut: the reason a shell did
//! not start, the path of a file. The UI font is monospaced, so a row is a number of cells.

use unicode_width::UnicodeWidthChar as _;

use crate::draw::{TextSize, UiText};

/// `text` in rows of at most `cols` cells: broken after a space where there is one, else in the
/// middle of a word. It allocates nothing (the paint path uses it).
pub(crate) fn wrapped(text: &str, cols: usize) -> impl Iterator<Item = &str> {
    let mut rest = text;
    std::iter::from_fn(move || {
        if rest.is_empty() {
            return None;
        }
        let (row, below) = rest.split_at_checked(row_end(rest, cols)).unwrap_or((rest, ""));
        rest = below.trim_start_matches(' ');
        Some(row.trim_end_matches(' '))
    })
}

/// The cells of the UI font in `width` pixels.
pub(crate) fn cells(width: u32, text: &UiText) -> usize {
    usize::try_from(width / text.width(" ", TextSize::Body).max(1)).unwrap_or(usize::MAX)
}

/// Where the first row of `text` ends: at least one character, so every call goes on.
fn row_end(text: &str, cols: usize) -> usize {
    let (mut cells, mut last_space) = (0, None);
    for (at, ch) in text.char_indices() {
        cells += ch.width().unwrap_or(1);
        if ch == ' ' {
            last_space = Some(at + ch.len_utf8());
        } else if cells > cols && at > 0 {
            return last_space.unwrap_or(at);
        }
    }
    text.len()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rows(text: &str, cols: usize) -> Vec<&str> {
        wrapped(text, cols).collect()
    }

    #[test]
    fn rows_break_at_spaces_and_in_words_that_do_not_fit() {
        assert_eq!(rows("not found", 9), ["not found"]);
        assert_eq!(rows("the shell is not there", 9), ["the shell", "is not", "there"]);
        assert_eq!(rows("in /usr/local/bin", 8), ["in", "/usr/loc", "al/bin"]);
        assert_eq!(rows("", 8), Vec::<&str>::new());
        assert_eq!(rows("abc", 0), ["a", "b", "c"], "never without end");
    }

    #[test]
    fn wide_characters_take_two_cells() {
        assert_eq!(rows("日本語", 4), ["日本", "語"]);
    }
}
