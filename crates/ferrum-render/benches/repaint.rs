//! NFR-PERF-03: full repaint of a 200×60 screen at most 2.5 ms CPU, on dense text (every cell a
//! glyph, maintainer decision Q-19) and on the typical mix, plus the incremental frame of four
//! changed rows (`docs/02` §6). The embedded font at the default size, 13 pt (`docs/14` Q-30),
//! which is 13 logical px (Q-36), at scale 1.0, glyphs already cached: steady state; the dense
//! screen also at scale 2.0 (`HiDPI`, four times the pixels). `cargo xtask bench` gates the full
//! repaints at scale 1.0 at 5 ms, 2× the target (`docs/08` §8). Q-35: they are measured on the
//! maintainer's Mac and on the GitHub-hosted runners of the three OS.

#![allow(clippy::expect_used, reason = "bench setup: a failed expectation aborts the run")]

use std::hint::black_box;

use criterion::{Criterion, criterion_group, criterion_main};
use ferrum_render::font::{EMBEDDED_FAMILY, Family, FontSpec, Fonts};
use ferrum_render::{Frame, Glyphs, Grid, Overlay, Painter, Rect, Row, Target};

#[path = "../tests/support/screens.rs"]
mod screens;

use screens::{BACKGROUND, COLS, Mix, ROWS};

/// The default font size of the settings (13 pt, `docs/14` Q-30) in logical px (1:1, Q-36).
const FONT_PX: f32 = 13.0;
/// The glyph cache default (`docs/02` §6).
const CACHE_BYTES: usize = 3 << 20;
/// Enough to fill the table of shaped runs many times.
const EARLIER_SCREENS: u64 = 50;

struct Bench {
    glyphs: Glyphs,
    painter: Painter,
    pixels: Vec<u32>,
    grid: Grid,
}

impl Bench {
    fn new(scale_factor: f32) -> Self {
        let fonts = Fonts::new(Family::Embedded, None).expect("embedded font");
        let spec =
            FontSpec { size_px: FONT_PX, scale_factor, line_height: 1.0, letter_spacing_px: 0.0 };
        let metrics = fonts.cell_metrics(&spec).expect("metrics");
        let (width, height) = (u32::from(COLS) * metrics.width, u32::from(ROWS) * metrics.height);
        let grid = Grid {
            pane: Rect::new(0, 0, width, height),
            x: 0,
            y: 0,
            cols: COLS,
            rows: ROWS,
            metrics,
            background: BACKGROUND,
        };
        let pixels = vec![0; usize::try_from(width * height).expect("buffer")];
        Self { glyphs: Glyphs::new(fonts, CACHE_BYTES), painter: Painter::new(), pixels, grid }
    }

    fn paint(&mut self, rows: &[Row<'_>], buffer_age: u8) -> usize {
        let (width, height) = (self.grid.pane.width, self.grid.pane.height);
        let mut target = Target::new(&mut self.pixels, width, height).expect("target");
        let overlay = Overlay::default();
        let frame = Frame { grid: self.grid, rows, overlay, buffer_age, covered: Rect::default() };
        self.painter.paint(&mut self.glyphs, &mut target, &frame).len()
    }
}

fn full_repaint(c: &mut Criterion) {
    let mut group = c.benchmark_group("render_repaint");
    let cases = [
        ("dense_200x60", Mix::Dense, 1.0),
        ("typical_200x60", Mix::Typical, 1.0),
        ("dense_200x60_2x", Mix::Dense, 2.0),
    ];
    for (name, mix, scale) in cases {
        let screen = screens::screen(mix, COLS, ROWS, 0x5EED);
        let rows = screens::rows(&screen);
        let mut bench = Bench::new(scale);
        let _warm = bench.paint(&rows, 0);
        group.bench_function(name, |b| b.iter(|| black_box(bench.paint(black_box(&rows), 0))));
    }
    // `FR-TERM-019`: the dense screen with ligatures on; off is `dense_200x60`. In a new window,
    // and after other screens, when the table of shaped runs is full of what scrolled away.
    let screen = screens::screen(Mix::Dense, COLS, ROWS, 0x5EED);
    let rows = screens::rows(&screen);
    for (name, earlier) in
        [("dense_ligatures_200x60", 0), ("dense_ligatures_scrolled_200x60", EARLIER_SCREENS)]
    {
        let mut bench = Bench::new(1.0);
        bench.glyphs.set_ligatures(&[EMBEDDED_FAMILY.to_owned()]);
        for seed in 1..=earlier {
            let screen = screens::screen(Mix::Dense, COLS, ROWS, seed);
            let _scrolled = bench.paint(&screens::rows(&screen), 0);
        }
        let _warm = bench.paint(&rows, 0);
        group.bench_function(name, |b| b.iter(|| black_box(bench.paint(black_box(&rows), 0))));
    }
    group.finish();
}

fn four_rows(c: &mut Criterion) {
    let mut group = c.benchmark_group("render_repaint");
    let screen = screens::screen(Mix::Typical, COLS, ROWS, 0x5EED);
    let mut changed = screen.clone();
    for row in changed.iter_mut().skip(10).take(4) {
        row.rotate_left(1);
    }
    let (a, b) = (screens::rows(&screen), screens::rows(&changed));
    let mut bench = Bench::new(1.0);
    let _warm = (bench.paint(&a, 0), bench.paint(&b, 1));
    let mut flip = false;
    group.bench_function("damage_4_rows", |bencher| {
        bencher.iter(|| {
            flip = !flip;
            black_box(bench.paint(if flip { &a } else { &b }, 1))
        });
    });
    group.finish();
}

/// A notch of the wheel (`docs/03` §4): the text moves three rows.
fn scrolled(c: &mut Criterion) {
    let mut group = c.benchmark_group("render_repaint");
    let lines = screens::screen(Mix::Dense, COLS, ROWS + 12, 0x5EED);
    let lines = screens::rows(&lines);
    let mut bench = Bench::new(1.0);
    let page = usize::from(ROWS);
    let mut pages = [0, 3, 6, 9, 12, 9, 6, 3]
        .iter()
        .filter_map(|&first| lines.get(first..first + page))
        .cycle();
    let mut paint = |age| pages.next().map(|page| bench.paint(page, age));
    let _warm = (paint(0), paint(1));
    group.bench_function("scrolled_3_rows", |bencher| bencher.iter(|| black_box(paint(1))));
    group.finish();
}

criterion_group!(benches, full_repaint, four_rows, scrolled);
criterion_main!(benches);
