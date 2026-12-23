//! The text of a row whose font has ligatures (`FR-TERM-019`). Cells side by side in one style
//! and in the same colors are shaped together; a selection, a highlight or a change of color
//! therefore ends a run, and the cursor's cell is in none, so it shows its own character. Every
//! glyph is drawn at the column of its cell.

use super::cell::{Cell, CellText, CellWidth, Row};
use super::row::{Context, cell_of, draw_text as draw_cell, placement};
use crate::glyph::{ITSELF, MAX_RUN, NOTHING};

/// Draws the text of row `y`; the cursor is in column `cursor`.
pub(super) fn draw_text(
    cx: &mut Context<'_, '_>,
    y: u16,
    row: Option<Row<'_>>,
    cursor: Option<u16>,
) {
    let mut col = 0;
    while col < cx.grid.cols {
        let Some(cell) = cell_of(row, col) else { return };
        let mut run = [0; MAX_RUN];
        let len = if cursor == Some(col) { 0 } else { read_run(cx, row, (col, cursor), &mut run) };
        let run = run.get(..len).unwrap_or_default();
        if run.len() < 2 {
            draw_cell(cx, y, col, (cell, row));
            col = col.saturating_add(1);
            continue;
        }
        let glyphs = cx.glyphs.ligate(run, cell.style, &cx.grid.metrics);
        for (ch, id) in run.iter().zip(glyphs) {
            if id == ITSELF {
                let text = CellText::Char(char::from(*ch));
                draw_cell(cx, y, col, (Cell { text, ..cell }, row));
            } else if id != NOTHING {
                let fg = cx.colors.get(usize::from(col)).map_or(cell.fg, |&(fg, _)| fg);
                let place = placement(cx, (col, y), fg, CellWidth::Single);
                cx.glyphs.draw_ligated(cx.target, (*ch, cell.style), id, &place);
            }
            col = col.saturating_add(1);
        }
    }
}

/// Reads the characters of the run that starts at `col` into `run` and returns how many there
/// are.
fn read_run(
    cx: &Context<'_, '_>,
    row: Option<Row<'_>>,
    (col, cursor): (u16, Option<u16>),
    run: &mut [u8; MAX_RUN],
) -> usize {
    let colors = cx.colors.get(usize::from(col));
    let first = cell_of(row, col).map(|cell| cell.style);
    let mut len = 0;
    for at in col..cx.grid.cols {
        let next = cell_of(row, at)
            .filter(|cell| Some(cell.style) == first && cursor != Some(at))
            .filter(|_| cx.colors.get(usize::from(at)) == colors)
            .and_then(|cell| ascii(&cell));
        let Some(ch) = next else { return len };
        let Some(slot) = run.get_mut(len) else { return cut(run) };
        *slot = ch;
        len += 1;
    }
    len
}

/// The character of a cell that can be part of a ligature.
fn ascii(cell: &Cell) -> Option<u8> {
    match cell.text {
        CellText::Char(ch) if cell.width == CellWidth::Single && ch.is_ascii_graphic() => {
            u8::try_from(ch).ok()
        }
        _ => None,
    }
}

/// Where to divide a run longer than `run`: between two letters or digits, the last ones, so no
/// sign made of punctuation is cut in two. A font that joins letters too (`www`, `0xFF`) may show
/// one of those apart there: only its look changes, every cell keeps its character.
// shortcut: with none (a line of signs only) its first cells are drawn as they are and only the
// last ones can be a ligature; shape longer runs if programs draw such lines with ligatures.
fn cut(run: &[u8; MAX_RUN]) -> usize {
    let is_word = |pair: &[u8]| pair.iter().all(u8::is_ascii_alphanumeric);
    run.windows(2).rposition(is_word).map_or(1, |at| at + 1)
}

#[cfg(test)]
mod tests;
