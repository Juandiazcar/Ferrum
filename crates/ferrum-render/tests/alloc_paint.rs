//! Painting is a hot path (`docs/05` §6, `docs/08` §2): once the glyphs on screen are
//! cached, painting frames (full and incremental, highlights, images, cursor and selection moving,
//! clusters, box drawing, decorations) allocates nothing. One test per binary: `dhat`
//! profiles the process.

#![allow(clippy::unwrap_used, reason = "test code: a failed expectation is a failed test")]

use ferrum_render::font::{CellMetrics, Family, FontSpec, Fonts};
use ferrum_render::{
    Cell, CellText, CellWidth, Cursor, CursorShape, Frame, Glyphs, Grid, Highlight, ImageLayer,
    ImageStrip, MAX_BUFFER_AGE, Overlay, Painter, Picture, Rect, Row, Rows, Selection,
    SelectionKind, Strokes, Target, Underline,
};

#[path = "support/screens.rs"]
mod screens;

#[cfg(not(miri))] // dhat is not supported under Miri
#[global_allocator]
static ALLOC: dhat::Alloc = dhat::Alloc;

/// Frames measured: enough to move the cursor through all four shapes and the selection
/// through both kinds many times, over both screens, every buffer age the history keeps and a screen
/// scrolled by a row, whose rows are moved.
const PASSES: u16 = 100;
/// A color no theme paints.
const MARK: u32 = 0x00FF_00FF;
/// Frames painted before measuring, so every glyph is cached and every buffer has grown to its
/// working size: the overlays repeat with a period of 8 (four cursor shapes × two kinds of
/// selection).
const WARM_UP: u16 = 8;
const SHAPES: [CursorShape; 4] =
    [CursorShape::Block, CursorShape::Bar, CursorShape::Underline, CursorShape::Hollow];

fn blocks() -> u64 {
    dhat::HeapStats::get().total_blocks
}

/// A screen of every kind of cell: dense text, then a row of the rarer ones.
fn screen(seed: u64) -> Vec<Vec<Cell>> {
    let mut screen = screens::screen(screens::Mix::Dense, screens::COLS, screens::ROWS, seed);
    let special = [
        Cell {
            text: CellText::Cluster { start: 0, len: 3 },
            ..Cell::blank(screens::FOREGROUND, screens::BACKGROUND)
        },
        Cell {
            text: CellText::Char('╋'),
            underline: Underline::Curly,
            ..Cell::blank(screens::FOREGROUND, screens::BACKGROUND)
        },
        Cell {
            text: CellText::Char('▒'),
            strokes: Strokes::STRIKEOUT.with(Strokes::OVERLINE),
            ..Cell::blank(screens::FOREGROUND, screens::BACKGROUND)
        },
        Cell {
            text: CellText::Char('\u{E0B0}'),
            underline: Underline::Double,
            ..Cell::blank(screens::FOREGROUND, screens::BACKGROUND)
        },
        Cell {
            text: CellText::Char('W'),
            width: CellWidth::Wide,
            underline: Underline::Dotted,
            ..Cell::blank(screens::FOREGROUND, screens::BACKGROUND)
        },
        Cell {
            text: CellText::Empty,
            width: CellWidth::Spacer,
            underline: Underline::Dashed,
            ..Cell::blank(screens::FOREGROUND, screens::BACKGROUND)
        },
    ];
    if let Some(row) = screen.get_mut(0) {
        row.splice(0..special.len(), special);
    }
    screen
}

fn rows(screen: &[Vec<Cell>]) -> Vec<Row<'_>> {
    screen.iter().map(|cells| Row { cells, clusters: "e\u{301}" }).collect()
}

/// A screen with search matches and a translucent image, scaled up, on every row. They scroll with
/// the text, and are elsewhere for another `place`.
struct Matches<'a> {
    rows: &'a [Row<'a>],
    /// The line of the text in the first row.
    first: u16,
    place: u16,
}

impl Rows for Matches<'_> {
    fn row(&self, y: u16) -> Option<Row<'_>> {
        self.rows.row(y)
    }

    fn highlights(&self, y: u16, out: &mut Vec<Highlight>) {
        let from = (self.place + self.first + y) % 8;
        let fg = Some(screens::BACKGROUND);
        out.extend((0..4).map(|index| {
            let from = from + index * 16;
            Highlight { from, to: from + 5, bg: screens::FOREGROUND, fg }
        }));
    }

    fn images(&self, y: u16, draw: &mut dyn FnMut(&ImageStrip, Picture<'_>)) {
        const PIXELS: [u8; 4 * 64 * 64] = [100; 4 * 64 * 64];
        let layers = [ImageLayer::Backdrop, ImageLayer::UnderText, ImageLayer::OverText];
        for layer in layers {
            let strip = ImageStrip {
                image: 1,
                left: i64::from(self.place),
                top: i64::from(self.first + y) * 16,
                size: (400, 600),
                source: [0, 0, 64, 64],
                columns: (0, screens::COLS),
                layer,
            };
            draw(
                &strip,
                Picture { pixels: &PIXELS, size: (64, 64), original: (64, 64), fade: None },
            );
        }
    }
}

fn overlay(pass: u16) -> Overlay {
    let cursor = Cursor {
        col: pass % screens::COLS,
        row: pass % screens::ROWS,
        shape: SHAPES.get(usize::from(pass % 4)).copied().unwrap_or(CursorShape::Block),
        color: screens::FOREGROUND,
        text_color: screens::BACKGROUND,
    };
    let selection = Selection {
        start: (pass % 7, 2),
        end: (pass % 11, 5 + pass % 3),
        kind: if pass.is_multiple_of(2) { SelectionKind::Linear } else { SelectionKind::Block },
        bg: screens::FOREGROUND,
        fg: Some(screens::BACKGROUND),
    };
    Overlay { cursor: Some(cursor), selection: Some(selection) }
}

fn grid(metrics: CellMetrics) -> Grid {
    let (width, height) =
        (u32::from(screens::COLS) * metrics.width, u32::from(screens::ROWS) * metrics.height);
    Grid {
        pane: Rect::new(0, 0, width, height),
        x: 0,
        y: 0,
        cols: screens::COLS,
        rows: screens::ROWS,
        metrics,
        background: screens::BACKGROUND,
    }
}

fn painting_allocates_nothing_in_steady_state() {
    paints_without_allocating(&[]);
    // `FR-TERM-019`: the runs on screen are remembered, or shaped again without allocating.
    paints_without_allocating(&[ferrum_render::font::EMBEDDED_FAMILY.to_owned()]);
}

fn paints_without_allocating(ligature_fonts: &[String]) {
    let fonts = Fonts::new(Family::Embedded, None).unwrap();
    let spec =
        FontSpec { size_px: 13.0, scale_factor: 1.0, line_height: 1.0, letter_spacing_px: 0.0 };
    let grid = grid(fonts.cell_metrics(&spec).unwrap());
    let (width, height) = (grid.pane.width, grid.pane.height);
    let (a, b) = (screen(1), screen(2));
    let (rows_a, rows_b) = (rows(&a), rows(&b));
    let mut pixels = vec![0; usize::try_from(width * height).unwrap()];
    let mut glyphs = Glyphs::new(fonts, 3 << 20);
    glyphs.set_ligatures(ligature_fonts);
    let mut painter = Painter::new();
    let mut paint = |rows: &[Row<'_>], (first, place): (u16, u16), pass: u16, buffer_age: u8| {
        let rows = rows.get(usize::from(first)..).unwrap();
        let (rows, overlay) = (&Matches { rows, first, place }, overlay(pass));
        // A mark no painted row leaves in the last pixel of a row below the selection.
        let mark = usize::try_from(width * grid.metrics.height * 20).unwrap() - 1;
        let above = mark - usize::try_from(width * grid.metrics.height).unwrap();
        *pixels.get_mut(mark).unwrap() = MARK;
        let mut target = Target::new(&mut pixels, width, height).unwrap();
        let frame = Frame { grid, rows, overlay, buffer_age, covered: Rect::default() };
        let damaged = painter.paint(&mut glyphs, &mut target, &frame).len();
        (damaged, pixels.get(above) == Some(&MARK))
    };
    // Warm-up: every glyph is rasterized and every buffer grows to its working size once.
    for pass in 0..WARM_UP {
        let (a, b) = (paint(&rows_a, (0, pass), pass, 0), paint(&rows_b, (0, pass), pass, 1));
        assert!(!a.1 && !b.1, "another screen: nothing is moved");
    }

    let _profiler = dhat::Profiler::builder().testing().build();
    let before = blocks();
    let (mut damaged, mut moved) = (0, 0);
    for pass in 0..PASSES {
        let rows = if pass.is_multiple_of(2) { &rows_a } else { &rows_b };
        let age = u8::try_from(pass).unwrap() % (MAX_BUFFER_AGE + 1);
        let (rects, is_moved) = match pass % 6 {
            // Every third pair of frames is the same screen, scrolled by a row.
            0 => paint(&rows_a, (0, pass), pass, age),
            1 => paint(&rows_a, (1, pass - 1), pass, 1),
            _ => paint(rows, (0, pass), pass, age),
        };
        (damaged, moved) = (damaged + rects, moved + usize::from(is_moved));
    }
    assert!(moved > usize::from(PASSES / 8), "the rows that stay were moved: {moved}");
    assert!(damaged > 0, "frames were painted");
    assert_eq!(blocks() - before, 0, "steady-state painting allocates: {ligature_fonts:?}");
}

fn main() {
    ferrum_testkit::single_test::single_test(
        "painting_allocates_nothing_in_steady_state",
        painting_allocates_nothing_in_steady_state,
    );
}
