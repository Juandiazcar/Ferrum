use super::history::MAX_BUFFER_AGE;
use super::*;
use crate::font::{BOLD_WEIGHT, Family, FontSpec, Fonts, Slant, TextStyle};
use crate::synth::Underline;
use crate::test_fonts::fixture_fonts;

const BG: Rgb = Rgb::new(16, 18, 20);
const FG: Rgb = Rgb::new(215, 218, 224);
const PAD: u32 = 3;

pub(super) struct Screen {
    pub(super) glyphs: Glyphs,
    painter: Painter,
    pub(super) pixels: Vec<u32>,
    width: u32,
    height: u32,
    pub(super) grid: Grid,
}

impl Screen {
    pub(super) fn new(cols: u16, rows: u16) -> Self {
        Self::with_fonts(cols, rows, Fonts::new(Family::Embedded, None).unwrap())
    }

    fn with_fonts(cols: u16, rows: u16, fonts: Fonts) -> Self {
        let spec =
            FontSpec { size_px: 12.0, scale_factor: 1.0, line_height: 1.0, letter_spacing_px: 0.0 };
        let metrics = fonts.cell_metrics(&spec).unwrap();
        let width = u32::from(cols) * metrics.width + 2 * PAD;
        let height = u32::from(rows) * metrics.height + 2 * PAD;
        let grid = Grid {
            pane: Rect::new(0, 0, width, height),
            x: PAD,
            y: PAD,
            cols,
            rows,
            metrics,
            background: BG,
        };
        let pixels = vec![0xDEAD; usize::try_from(width * height).unwrap()];
        Self {
            glyphs: Glyphs::new(fonts, 3 << 20),
            painter: Painter::new(),
            pixels,
            width,
            height,
            grid,
        }
    }

    pub(super) fn paint(
        &mut self,
        rows: &[Row<'_>],
        overlay: Overlay,
        buffer_age: u8,
    ) -> Vec<Rect> {
        self.paint_rows(rows, overlay, buffer_age)
    }

    /// Paints lines `first..` of `lines`, the cursor in the third row.
    fn scroll_to(&mut self, lines: &[Vec<Cell>], first: usize, held: (u8, Rect)) -> Vec<Rect> {
        let shown = lines.iter().skip(first).take(usize::from(self.grid.rows));
        let rows: Vec<Row<'_>> = shown.map(|cells| Row { cells, clusters: "" }).collect();
        let cursor = Cursor { col: 1, row: 2, shape: CursorShape::Bar, color: FG, text_color: BG };
        let overlay = Overlay { cursor: Some(cursor), selection: None };
        let mut target = Target::new(&mut self.pixels, self.width, self.height).unwrap();
        let (buffer_age, covered) = held;
        let frame = Frame { grid: self.grid, rows: rows.as_slice(), overlay, buffer_age, covered };
        self.painter.paint(&mut self.glyphs, &mut target, &frame).to_vec()
    }

    fn paint_rows<R: Rows + ?Sized>(&mut self, rows: &R, overlay: Overlay, age: u8) -> Vec<Rect> {
        let mut target = Target::new(&mut self.pixels, self.width, self.height).unwrap();
        let frame =
            Frame { grid: self.grid, rows, overlay, buffer_age: age, covered: Rect::default() };
        self.painter.paint(&mut self.glyphs, &mut target, &frame).to_vec()
    }

    fn pixel(&self, x: u32, y: u32) -> Rgb {
        Rgb::from_pixel(self.pixels[(y * self.width + x) as usize])
    }

    pub(super) fn cell_pixels(&self, col: u16, row: u16) -> Vec<Rgb> {
        let cell = self.grid.cell_rect(col, row);
        (cell.y..cell.bottom())
            .flat_map(|y| (cell.x..cell.right()).map(move |x| (x, y)))
            .map(|(x, y)| self.pixel(x, y))
            .collect()
    }
}

pub(super) fn text(line: &str) -> Vec<Cell> {
    line.chars().map(|ch| Cell { text: CellText::Char(ch), ..Cell::blank(FG, BG) }).collect()
}

#[test]
fn the_first_frame_touches_every_pixel_and_damages_the_pane() {
    let mut screen = Screen::new(6, 2);
    let line = text("hello");
    let damage = screen.paint(&[Row { cells: &line, clusters: "" }], Overlay::default(), 0);
    assert_eq!(damage, [screen.grid.pane]);
    assert!(
        screen.pixels.iter().all(|&pixel| pixel >> 24 == 0 && pixel != 0xDEAD),
        "no stale pixel"
    );
    assert_eq!(screen.pixel(0, 0), BG, "padding");
    assert!(screen.cell_pixels(0, 0).iter().any(|&pixel| pixel != BG), "the h is drawn");
    assert!(screen.cell_pixels(5, 0).iter().all(|&pixel| pixel == BG), "past the row's end");
}

#[test]
fn an_unchanged_frame_paints_nothing_and_a_changed_row_only_that_row() {
    let mut screen = Screen::new(6, 3);
    let (a, b) = (text("aaa"), text("bbb"));
    let rows = [Row { cells: &a, clusters: "" }, Row { cells: &b, clusters: "" }];
    let _first = screen.paint(&rows, Overlay::default(), 0);
    let before = screen.pixels.clone();
    assert_eq!(screen.paint(&rows, Overlay::default(), 1), []);
    assert_eq!(screen.pixels, before);
    let c = text("bcb");
    let changed = [rows[0], Row { cells: &c, clusters: "" }];
    assert_eq!(screen.paint(&changed, Overlay::default(), 1), [screen.grid.row_rect(1)]);
    assert_ne!(screen.pixels, before);
}

#[test]
fn an_older_buffer_also_repaints_what_changed_in_the_frames_it_missed() {
    let mut screen = Screen::new(4, 2);
    let (a, b) = (text("a"), text("b"));
    let _f1 = screen.paint(
        &[Row { cells: &a, clusters: "" }, Row { cells: &a, clusters: "" }],
        Overlay::default(),
        0,
    );
    let _f2 = screen.paint(
        &[Row { cells: &b, clusters: "" }, Row { cells: &a, clusters: "" }],
        Overlay::default(),
        1,
    );
    // A double-buffered backend hands back the buffer of frame 1: row 0 changed since then.
    let damage = screen.paint(
        &[Row { cells: &b, clusters: "" }, Row { cells: &a, clusters: "" }],
        Overlay::default(),
        2,
    );
    assert_eq!(damage, [screen.grid.row_rect(0)]);
    // Undefined contents or an age past the history repaint everything.
    let rows = [Row { cells: &b, clusters: "" }, Row { cells: &a, clusters: "" }];
    assert_eq!(screen.paint(&rows, Overlay::default(), 0), [screen.grid.pane]);
    assert_eq!(screen.paint(&rows, Overlay::default(), MAX_BUFFER_AGE + 1), [screen.grid.pane]);
}

/// Buffers in turn, as a presenter gives them, scrolled both ways by one row and by several:
/// each frame shows what a whole repaint shows.
#[test]
fn a_scrolled_buffer_shows_what_a_whole_repaint_shows() {
    let lines: Vec<_> = (0..40).map(|n| text(&format!("g\u{2588}j{n}"))).collect();
    for buffers in 1..=6 {
        let (mut moved, mut whole) = (Screen::new(6, 8), Screen::new(6, 8));
        let mut others = vec![moved.pixels.clone(); usize::from(buffers) - 1];
        for (frame, first) in [9, 10, 11, 14, 14, 13, 12, 5, 4, 30, 29, 31].into_iter().enumerate()
        {
            let age = if frame < usize::from(buffers) { 0 } else { buffers };
            let _damage = moved.scroll_to(&lines, first, (age, Rect::default()));
            let _whole = whole.scroll_to(&lines, first, (0, Rect::default()));
            assert_eq!(moved.pixels, whole.pixels, "{buffers} buffers, frame {frame}");
            others.push(std::mem::take(&mut moved.pixels));
            moved.pixels = others.remove(0);
        }
    }
}

/// ADR 0029: the third surface of macOS waits until the compositor holds both others, 4 to 13 frames.
/// Only the rows that changed meanwhile are painted then, not the window.
#[test]
fn a_buffer_of_many_frames_ago_is_not_painted_whole() {
    let mut screen = Screen::new(4, 3);
    let (a, others) = (text("a"), ["b", "c"].map(text));
    let mut paint = |changed: &[Cell], age| {
        let rows = [&a[..], changed, &a[..]].map(|cells| Row { cells, clusters: "" });
        screen.paint(&rows, Overlay::default(), age)
    };
    let _first = paint(&a, 0);
    for frame in 0..12 {
        let _other_buffers = paint(&others[frame % 2], 1);
    }
    let damage = paint(&others[0], 13);
    assert_eq!(damage, [screen.grid.row_rect(1)]);
}

/// The rows that stay are moved, not painted: a mark left in the buffer moves with its row. Under
/// something painted over it a row stays, or that would move too.
#[test]
fn a_scroll_paints_only_the_new_rows() {
    let lines: Vec<_> = (0..20).map(|n| text(&format!("{n}"))).collect();
    let mark = |screen: &Screen, row| {
        let cell = screen.grid.cell_rect(5, row);
        (cell.y * screen.width + cell.x) as usize
    };
    let cases = [(6, 7, Some(4)), (4, 7, Some(6)), (6, 5, None), (4, 5, None), (6, 4, Some(4))];
    for (to, covered, moved_to) in cases {
        let mut screen = Screen::new(6, 8);
        let _first = screen.scroll_to(&lines, 5, (0, Rect::default()));
        let over = screen.grid.cell_rect(0, covered);
        let at = mark(&screen, 5);
        screen.pixels[at] = FG.pixel();
        let damage = screen.scroll_to(&lines, to, (1, over));
        assert_eq!(damage, [screen.grid.area()], "every row looks different");
        let found = (0..8).find(|&row| screen.pixels[mark(&screen, row)] == FG.pixel());
        assert_eq!(found, moved_to, "to line {to}, row {covered} covered");
    }
}

/// The window grew smaller: a frame of the old rows, then one of fewer rows into the other buffer;
/// the first buffer comes back and shows nothing of the old rows below the grid.
#[test]
fn a_buffer_of_the_layout_before_is_painted_in_full() {
    let mut screen = Screen::new(4, 3);
    let a = text("aaaa");
    let rows = [Row { cells: &a, clusters: "" }; 3];
    let _old_layout = screen.paint(&rows, Overlay::default(), 0);
    let first_buffer = screen.pixels.clone();
    screen.grid.rows = 2;
    let _other_buffer = screen.paint(&rows, Overlay::default(), 0);
    screen.pixels = first_buffer;
    assert_eq!(screen.paint(&rows, Overlay::default(), 2), [screen.grid.pane]);
    assert!(screen.cell_pixels(0, 2).iter().all(|&pixel| pixel == BG));
}

#[test]
fn adjacent_dirty_rows_merge_into_one_rectangle() {
    let mut screen = Screen::new(4, 3);
    let (a, b) = (text("a"), text("b"));
    let _first = screen.paint(&[Row { cells: &a, clusters: "" }; 3], Overlay::default(), 0);
    let damage = screen.paint(&[Row { cells: &b, clusters: "" }; 3], Overlay::default(), 1);
    let area = screen.grid.area();
    assert_eq!(damage, [area]);
}

#[test]
fn cursor_shapes() {
    let mut screen = Screen::new(4, 1);
    let line = text("ab");
    let rows = [Row { cells: &line, clusters: "" }];
    let red = Rgb::new(255, 0, 0);
    let cursor = |shape| Overlay {
        cursor: Some(Cursor { col: 0, row: 0, shape, color: red, text_color: BG }),
        selection: None,
    };
    let _block = screen.paint(&rows, cursor(CursorShape::Block), 0);
    let cell = screen.cell_pixels(0, 0);
    assert!(
        cell.contains(&red) && cell.iter().all(|&pixel| pixel != FG),
        "block: cursor color, text in the text color"
    );
    let damage = screen.paint(&rows, cursor(CursorShape::Bar), 1);
    assert_eq!(damage, [screen.grid.row_rect(0)], "the cursor is part of the row hash");
    let stroke = screen.grid.metrics.stroke;
    let bar = screen.grid.cell_rect(0, 0);
    assert!((bar.y..bar.bottom()).all(|y| screen.pixel(bar.x, y) == red));
    assert_ne!(screen.pixel(bar.x + stroke, bar.y), red);
    let _hollow = screen.paint(&rows, cursor(CursorShape::Hollow), 1);
    assert_eq!(screen.pixel(bar.right() - 1, bar.bottom() - 1), red);
    assert_ne!(
        screen.pixel(bar.x + bar.width / 2, bar.y + bar.height / 2 - 1),
        red,
        "hollow inside"
    );
    let _underline = screen.paint(&rows, cursor(CursorShape::Underline), 1);
    assert_eq!(screen.pixel(bar.x + 1, bar.bottom() - 1), red);
    assert_ne!(screen.pixel(bar.x + 1, bar.y), red);
}

#[test]
fn selected_cells_take_the_selection_colors() {
    let mut screen = Screen::new(5, 1);
    let line = text("abcde");
    let blue = Rgb::new(0, 0, 200);
    let selection =
        Selection { start: (1, 0), end: (2, 0), kind: SelectionKind::Linear, bg: blue, fg: None };
    let _frame = screen.paint(
        &[Row { cells: &line, clusters: "" }],
        Overlay { cursor: None, selection: Some(selection) },
        0,
    );
    let cell = screen.grid.cell_rect(1, 0);
    assert_eq!(screen.pixel(cell.x, cell.y), blue);
    assert_eq!(screen.pixel(screen.grid.cell_rect(2, 0).x, cell.y), blue);
    assert_eq!(screen.pixel(screen.grid.cell_rect(3, 0).x, cell.y), BG);
}

/// One row with highlights.
struct Highlighted<'a>(Row<'a>, &'a [Highlight]);

impl Rows for Highlighted<'_> {
    fn row(&self, y: u16) -> Option<Row<'_>> {
        (y == 0).then_some(self.0)
    }

    fn highlights(&self, y: u16, out: &mut Vec<Highlight>) {
        out.extend(self.1.iter().filter(|_| y == 0));
    }
}

#[test]
fn highlights_are_under_the_selection_and_repaint_their_row() {
    let (one, two, three) = (Rgb::new(90, 0, 0), Rgb::new(0, 90, 0), Rgb::new(0, 0, 90));
    let mut screen = Screen::new(6, 2);
    let line = text("      ");
    let row = Row { cells: &line, clusters: "" };
    let _first = screen.paint(&[row], Overlay::default(), 0);
    let marks = [
        Highlight { from: 0, to: 4, bg: one, fg: None },
        Highlight { from: 1, to: 2, bg: two, fg: Some(BG) },
    ];
    let selection =
        Selection { start: (3, 0), end: (3, 0), kind: SelectionKind::Linear, bg: three, fg: None };
    let overlay = Overlay { cursor: None, selection: Some(selection) };
    let damage = screen.paint_rows(&Highlighted(row, &marks), overlay, 1);
    assert_eq!(damage, [screen.grid.row_rect(0)], "only the row that has them");
    let colors: Vec<Rgb> = (0..5).map(|col| screen.cell_pixels(col, 0)[0]).collect();
    assert_eq!(colors, [one, two, one, three, BG]);
    let past = [Highlight { from: 5, to: u16::MAX, bg: one, fg: None }];
    let _clipped = screen.paint_rows(&Highlighted(row, &past), Overlay::default(), 1);
    assert_eq!(screen.cell_pixels(5, 0)[0], one);
    let _gone = screen.paint(&[row], Overlay::default(), 1);
    assert_eq!(screen.cell_pixels(5, 0)[0], BG);
}

#[test]
fn decorations_styles_and_clusters_are_drawn() {
    let mut screen = Screen::new(8, 1);
    let mut cells = text("ab");
    cells[0].underline = Underline::Curly;
    cells[1].strokes = Strokes::STRIKEOUT;
    cells[1].style = TextStyle { weight: BOLD_WEIGHT, slant: Slant::Italic };
    cells.push(Cell { text: CellText::Cluster { start: 0, len: 3 }, ..Cell::blank(FG, BG) });
    cells.push(Cell { text: CellText::Char('─'), ..Cell::blank(FG, BG) });
    let _frame =
        screen.paint(&[Row { cells: &cells, clusters: "e\u{301}" }], Overlay::default(), 0);
    let metrics = screen.grid.metrics;
    let first = screen.grid.cell_rect(0, 0);
    let underline_row = first.y + metrics.underline_top;
    assert!(
        (first.x..first.right())
            .any(|x| screen.pixel(x, underline_row + 1) != BG
                || screen.pixel(x, underline_row) != BG)
    );
    let cluster = screen.cell_pixels(2, 0);
    assert!(cluster.iter().filter(|&&pixel| pixel != BG).count() > 4, "e with its accent");
    let line = screen.grid.cell_rect(3, 0);
    let middle = line.y + (metrics.height - metrics.stroke) / 2;
    assert!((line.x..line.right()).all(|x| screen.pixel(x, middle) == FG), "─ spans the cell");
}

#[test]
fn a_synthesized_glyph_on_a_wide_cell_covers_both_columns() {
    let mut screen = Screen::new(4, 1);
    let cells = [
        Cell { text: CellText::Char('█'), width: CellWidth::Wide, ..Cell::blank(FG, BG) },
        Cell { text: CellText::Empty, width: CellWidth::Spacer, ..Cell::blank(FG, BG) },
    ];
    let _frame = screen.paint(&[Row { cells: &cells, clusters: "" }], Overlay::default(), 0);
    assert!(screen.cell_pixels(0, 0).iter().all(|&pixel| pixel == FG));
    assert!(screen.cell_pixels(1, 0).iter().all(|&pixel| pixel == FG), "and its spacer");
    assert!(screen.cell_pixels(2, 0).iter().all(|&pixel| pixel == BG), "and nothing further");
}

#[test]
#[cfg_attr(miri, ignore = "fontdb maps the font files; Miri cannot map memory")]
fn a_wide_glyph_draws_into_its_spacer() {
    let (_dir, system) = fixture_fonts();
    let fonts = Fonts::new(Family::Embedded, Some(system)).unwrap();
    let mut screen = Screen::with_fonts(4, 1, fonts);
    let cells = [
        Cell { text: CellText::Char('😀'), width: CellWidth::Wide, ..Cell::blank(FG, BG) },
        Cell { text: CellText::Empty, width: CellWidth::Spacer, ..Cell::blank(FG, BG) },
    ];
    let _frame = screen.paint(&[Row { cells: &cells, clusters: "" }], Overlay::default(), 0);
    let inked = |col| screen.cell_pixels(col, 0).iter().filter(|&&pixel| pixel != BG).count();
    assert!(
        inked(0) > 0 && inked(1) > 0,
        "the emoji spans both columns: {} {}",
        inked(0),
        inked(1)
    );
    assert_eq!(inked(2), 0);
}

#[test]
fn cursors_on_a_wide_cell_span_both_columns() {
    let mut screen = Screen::new(4, 1);
    let cells = [
        Cell { text: CellText::Char('W'), width: CellWidth::Wide, ..Cell::blank(FG, BG) },
        Cell { text: CellText::Empty, width: CellWidth::Spacer, ..Cell::blank(FG, BG) },
    ];
    let rows = [Row { cells: &cells, clusters: "" }];
    let red = Rgb::new(255, 0, 0);
    let cursor = |shape| Overlay {
        cursor: Some(Cursor { col: 0, row: 0, shape, color: red, text_color: BG }),
        selection: None,
    };
    let (first, second) = (screen.grid.cell_rect(0, 0), screen.grid.cell_rect(1, 0));
    let _block = screen.paint(&rows, cursor(CursorShape::Block), 0);
    assert_eq!(screen.pixel(second.right() - 1, second.y), red, "block");
    assert_eq!(screen.pixel(second.right(), second.y), BG);
    let _underline = screen.paint(&rows, cursor(CursorShape::Underline), 1);
    assert_eq!(screen.pixel(second.right() - 1, second.bottom() - 1), red, "underline");
    let _hollow = screen.paint(&rows, cursor(CursorShape::Hollow), 1);
    assert_eq!(screen.pixel(second.right() - 1, second.y + 1), red, "hollow right edge");
    assert_ne!(screen.pixel(first.right() - 1, first.y + 1), red, "not at the first column's edge");
    assert_eq!(screen.pixel(second.right(), second.y), BG);
}

#[test]
fn new_selection_colors_repaint_the_selected_rows() {
    let mut screen = Screen::new(5, 2);
    let line = text("abcde");
    let rows = [Row { cells: &line, clusters: "" }; 2];
    let selection = |bg| Overlay {
        cursor: None,
        selection: Some(Selection {
            start: (1, 0),
            end: (2, 0),
            kind: SelectionKind::Linear,
            bg,
            fg: None,
        }),
    };
    let _first = screen.paint(&rows, selection(Rgb::new(0, 0, 200)), 0);
    let damage = screen.paint(&rows, selection(Rgb::new(200, 0, 0)), 1);
    assert_eq!(damage, [screen.grid.row_rect(0)]);
    assert_eq!(
        screen.pixel(screen.grid.cell_rect(1, 0).x, screen.grid.cell_rect(1, 0).y),
        Rgb::new(200, 0, 0)
    );
}

#[test]
fn new_fonts_with_the_same_metrics_repaint_everything() {
    let mut screen = Screen::new(5, 2);
    let line = text("abc");
    let rows = [Row { cells: &line, clusters: "" }; 2];
    let _first = screen.paint(&rows, Overlay::default(), 0);
    assert_eq!(screen.paint(&rows, Overlay::default(), 1), []);
    screen.glyphs.set_fonts(Fonts::new(Family::Embedded, None).unwrap());
    assert_eq!(screen.paint(&rows, Overlay::default(), 1), [screen.grid.pane]);
    screen.glyphs.set_antialias(crate::Antialias::Lcd);
    assert_eq!(screen.paint(&rows, Overlay::default(), 1), [screen.grid.pane]);
}

#[test]
fn a_grid_at_the_end_of_the_coordinate_space_paints_nothing_and_does_not_overflow() {
    let mut screen = Screen::new(6, 2);
    screen.grid.x = u32::MAX - 3;
    screen.grid.y = u32::MAX - 3;
    let line = text("██████");
    let rows = [Row { cells: &line, clusters: "" }; 2];
    let overlay = Overlay {
        cursor: Some(Cursor {
            col: 5,
            row: 1,
            shape: CursorShape::Hollow,
            color: FG,
            text_color: BG,
        }),
        selection: None,
    };
    let _frame = screen.paint(&rows, overlay, 0);
    assert!(screen.pixels.iter().all(|&pixel| pixel == BG.pixel()), "padding only");
}

#[test]
fn a_grid_larger_than_its_pane_is_clipped() {
    let mut screen = Screen::new(6, 2);
    screen.grid.pane = Rect::new(0, 0, screen.width / 2, screen.height / 2);
    let line = text("██████");
    let _frame = screen.paint(&[Row { cells: &line, clusters: "" }; 2], Overlay::default(), 0);
    assert_eq!(screen.pixel(screen.width - 1, screen.height - 1).pixel(), 0xDEAD);
    assert_eq!(screen.pixel(screen.width / 2 - 1, screen.height / 2 - 1), FG);
}
