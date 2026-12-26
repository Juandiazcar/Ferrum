//! Painting one row: backgrounds, images, text, decorations, images over the text, then the
//! cursor. Glyphs are drawn after every background of the row, so a glyph may overhang into the
//! next cell (a wide glyph into its spacer, an italic into its neighbor).
// perf: `render_repaint/*` (benches/repaint.rs) — backgrounds are filled on the row's first pixel
// line and copied down.

use super::Grid;
use super::cell::{Cell, CellText, CellWidth, Highlight, Row, Rows, Strokes};
use super::image;
use super::overlay::{Cursor, CursorShape, Overlay};
use crate::color::Rgb;
use crate::glyph::{Backdrop, Glyphs, Placement};
use crate::synth::{Decoration, Underline};
use crate::target::{Rect, Target};

/// What painting a row needs.
pub(crate) struct Context<'a, 'b> {
    pub(crate) glyphs: &'a mut Glyphs,
    pub(crate) target: &'a mut Target<'b>,
    pub(crate) grid: &'a Grid,
    /// The pane, the grid and the target intersected: nothing is drawn outside.
    pub(crate) clip: Rect,
    /// Text and background color of every column after the highlights, the selection and
    /// the block cursor.
    pub(crate) colors: &'a mut Vec<(Rgb, Rgb)>,
    /// The highlights of the row.
    pub(crate) highlights: &'a mut Vec<Highlight>,
}

/// Paints row `y` of `rows` (empty past the end of the viewport).
pub(crate) fn paint_row<R: Rows + ?Sized>(
    cx: &mut Context<'_, '_>,
    y: u16,
    rows: &R,
    overlay: &Overlay,
) {
    let row = rows.row(y);
    let blank = Cell::blank(cx.grid.background, cx.grid.background);
    let cell = |col| cell_of(row, col).unwrap_or(blank);
    resolve_colors(cx, y, &cell, overlay);
    fill_backgrounds(cx, y);
    // Past the row's cells there is only background.
    let cells = row.map_or(&[][..], |row| row.cells);
    rows.images(y, &mut |strip, picture| {
        if !strip.layer.is_over_text() {
            image::draw(cx, y, &cell, (strip, picture));
        }
    });
    let cursor = overlay.cursor.filter(|cursor| cursor.row == y).map(|cursor| cursor.col);
    if cx.glyphs.has_ligatures(&cx.grid.metrics) {
        super::ligature::draw_text(cx, y, row, cursor);
    } else {
        for (col, &cell) in (0..cx.grid.cols).zip(cells) {
            draw_text(cx, y, col, (cell, row));
        }
    }
    for (col, cell) in (0..cx.grid.cols).zip(cells) {
        draw_decorations(cx, y, col, cell);
    }
    rows.images(y, &mut |strip, picture| {
        if strip.layer.is_over_text() {
            image::draw(cx, y, &cell, (strip, picture));
        }
    });
    if let Some(cursor) =
        overlay.cursor.filter(|cursor| cursor.row == y && cursor.col < cx.grid.cols)
    {
        draw_cursor(cx, &cursor, cell(cursor.col).width);
    }
}

pub(super) fn cell_of(row: Option<Row<'_>>, col: u16) -> Option<Cell> {
    row?.cells.get(usize::from(col)).copied()
}

fn resolve_colors(
    cx: &mut Context<'_, '_>,
    y: u16,
    cell: &impl Fn(u16) -> Cell,
    overlay: &Overlay,
) {
    cx.colors.clear();
    cx.colors.extend((0..cx.grid.cols).map(|col| {
        let cell = cell(col);
        (cell.fg, cell.bg)
    }));
    let selected = overlay.selection.and_then(|selection| {
        let (from, to) = selection.columns(y, cx.grid.cols)?;
        Some(Highlight { from, to, bg: selection.bg, fg: selection.fg })
    });
    for span in cx.highlights.iter().chain(&selected) {
        for colors in cx.colors.iter_mut().take(usize::from(span.to)).skip(usize::from(span.from)) {
            *colors = (span.fg.unwrap_or(colors.0), span.bg);
        }
    }
    if let Some(cursor) =
        overlay.cursor.filter(|cursor| cursor.row == y && cursor.shape == CursorShape::Block)
    {
        let span = usize::try_from(columns(cell(cursor.col).width)).unwrap_or(1);
        let start = usize::from(cursor.col);
        for colors in cx.colors.iter_mut().skip(start).take(span) {
            *colors = (cursor.text_color, cursor.color);
        }
    }
}

/// Fills the backgrounds run by run on the row's first pixel line, then copies that line down.
fn fill_backgrounds(cx: &mut Context<'_, '_>, y: u16) {
    let rect = cx.grid.row_rect(y).intersect(&cx.clip);
    if rect.is_empty() {
        return;
    }
    let width = cx.grid.metrics.width;
    let mut col: u16 = 0;
    while let Some(&(_, bg)) = cx.colors.get(usize::from(col)) {
        let run =
            cx.colors.iter().skip(usize::from(col)).take_while(|(_, other)| *other == bg).count();
        let run = u16::try_from(run).unwrap_or(u16::MAX).max(1);
        let x = cx.grid.cell_rect(col, y).x;
        let line = Rect::new(x, rect.y, u32::from(run).saturating_mul(width), 1).intersect(&rect);
        cx.target.fill(line, bg);
        col = col.saturating_add(run);
    }
    cx.target.copy_line(rect.y, rect.y.saturating_add(1)..rect.bottom(), (rect.x, rect.width));
}

/// Cells a cell's glyph, block cursor or synthesized mask covers.
fn columns(width: CellWidth) -> u32 {
    match width {
        CellWidth::Wide => 2,
        CellWidth::Single | CellWidth::Spacer => 1,
    }
}

pub(super) fn placement(
    cx: &Context<'_, '_>,
    (col, y): (u16, u16),
    color: Rgb,
    width: CellWidth,
) -> Placement {
    let cell = cx.grid.cell_rect(col, y);
    Placement {
        x: cell.x,
        y: cell.y,
        metrics: cx.grid.metrics,
        color,
        clip: cx.clip,
        shift: (0, 0),
        subpixel: 0,
        // Cell backgrounds are opaque colors.
        backdrop: Backdrop::Opaque,
        cells: columns(width),
    }
}

pub(super) fn draw_text(
    cx: &mut Context<'_, '_>,
    y: u16,
    col: u16,
    (cell, row): (Cell, Option<Row<'_>>),
) {
    if cell.width == CellWidth::Spacer {
        return;
    }
    let fg = cx.colors.get(usize::from(col)).map_or(cell.fg, |&(fg, _)| fg);
    let place = placement(cx, (col, y), fg, cell.width);
    match cell.text {
        CellText::Empty | CellText::Char(' ') => {}
        CellText::Char(ch) => cx.glyphs.draw_char(cx.target, ch, cell.style, &place),
        CellText::Cluster { start, len } => {
            if let Some(text) = row.and_then(|row| row.cluster(start, len)) {
                cx.glyphs.draw_cluster(cx.target, text, cell.style, &place);
            }
        }
    }
}

fn draw_decorations(cx: &mut Context<'_, '_>, y: u16, col: u16, cell: &Cell) {
    let fg = cx.colors.get(usize::from(col)).map_or(cell.fg, |&(fg, _)| fg);
    if cell.underline != Underline::None {
        let place = placement(cx, (col, y), cell.underline_color, CellWidth::Single);
        cx.glyphs.draw_decoration(cx.target, Decoration::Underline(cell.underline), &place);
    }
    for (stroke, decoration) in
        [(Strokes::STRIKEOUT, Decoration::Strikeout), (Strokes::OVERLINE, Decoration::Overline)]
    {
        if cell.strokes.contains(stroke) {
            let place = placement(cx, (col, y), fg, CellWidth::Single);
            cx.glyphs.draw_decoration(cx.target, decoration, &place);
        }
    }
}

/// The underline, bar and hollow shapes, drawn over the text (the block is a color swap); a
/// cursor on a wide cell spans both of its columns.
fn draw_cursor(cx: &mut Context<'_, '_>, cursor: &Cursor, width: CellWidth) {
    let cell = cx.grid.cell_rect(cursor.col, cursor.row);
    let width = cell.width.saturating_mul(columns(width));
    let stroke = cx.grid.metrics.stroke.min(cell.height).min(width);
    let (bottom, right) = (cell.bottom().saturating_sub(stroke), cell.x.saturating_add(width));
    let rects = match cursor.shape {
        CursorShape::Block => return,
        CursorShape::Underline => [Rect::new(cell.x, bottom, width, stroke); 4],
        CursorShape::Bar => [Rect::new(cell.x, cell.y, stroke, cell.height); 4],
        CursorShape::Hollow => [
            Rect::new(cell.x, cell.y, width, stroke),
            Rect::new(cell.x, bottom, width, stroke),
            Rect::new(cell.x, cell.y, stroke, cell.height),
            Rect::new(right.saturating_sub(stroke), cell.y, stroke, cell.height),
        ],
    };
    for rect in rects {
        cx.target.fill(rect.intersect(&cx.clip), cursor.color);
    }
}
