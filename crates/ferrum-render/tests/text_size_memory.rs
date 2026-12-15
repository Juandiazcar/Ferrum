//! A new text size costs only glyphs in the glyph cache (`docs/03` §3 rule 4, Q-47): drawing the
//! same text at many sizes and weights grows the heap outside the cache by little, so no per-size
//! rasterizer or shaper state is kept unbounded. One test per binary: `dhat` profiles the whole
//! process.

#![allow(clippy::unwrap_used, reason = "test code: a failed expectation is a failed test")]

use ferrum_render::font::{BOLD_WEIGHT, Family, FontSpec, Fonts, Slant, TextStyle};
use ferrum_render::{Backdrop, Glyphs, Rgb, Target, TextRun};

#[cfg(not(miri))] // dhat is not supported under Miri
#[global_allocator]
static ALLOC: dhat::Alloc = dhat::Alloc;

/// A glyph cache that keeps every glyph drawn, so its own bytes are known exactly.
const CACHE_BYTES: usize = 16 << 20;
/// Text sizes drawn, in pixels: far more than the rasterizer's and the shaper's caches hold.
const SIZES_PX: std::ops::Range<u16> = 8..72;
/// Most heap outside the glyph cache after every size: the rasterizer's scratch image and
/// `swash`'s caches, which keep at most 8 fonts and 8 hinting instances per outline format
/// (measured: 19 KB on the Apple M2).
const MAX_OUTSIDE_BYTES: usize = 64 * 1024;
/// Width and height of the target the lines are drawn into.
const TARGET: (u32, u32) = (8_000, 96);

fn heap() -> usize {
    dhat::HeapStats::get().curr_bytes
}

fn a_new_text_size_costs_only_its_glyphs() {
    let _profiler = dhat::Profiler::builder().testing().build();
    let fonts = Fonts::new(Family::Embedded, None).unwrap();
    let text: String = (0x21_u8..0x7F).map(char::from).chain("é ñ ü ✓".chars()).collect();
    let mut pixels = vec![0; usize::try_from(TARGET.0 * TARGET.1).unwrap()];
    let mut glyphs = Glyphs::new(fonts, CACHE_BYTES);
    let before = heap();
    for size in SIZES_PX {
        let spec = FontSpec {
            size_px: f32::from(size),
            scale_factor: 1.0,
            line_height: 1.0,
            letter_spacing_px: 0.0,
        };
        let metrics = glyphs.fonts().cell_metrics(&spec).unwrap();
        let mut target = Target::new(&mut pixels, TARGET.0, TARGET.1).unwrap();
        let clip = target.bounds();
        for weight in [400, BOLD_WEIGHT] {
            let style = TextStyle { weight, slant: Slant::Upright };
            let (color, backdrop) = (Rgb::new(255, 255, 255), Backdrop::Opaque);
            let run = TextRun { text: &text, x: 0, y: 0, metrics, style, color, clip, backdrop };
            let _cells = glyphs.draw_text(&mut target, &run);
        }
    }
    let outside = (heap() - before).saturating_sub(glyphs.cache_bytes());
    assert!(outside <= MAX_OUTSIDE_BYTES, "{outside} bytes outside the glyph cache");
    assert!(glyphs.cache_bytes() < CACHE_BYTES, "the cache kept every glyph");
}

fn main() {
    ferrum_testkit::single_test::single_test(
        "a_new_text_size_costs_only_its_glyphs",
        a_new_text_size_costs_only_its_glyphs,
    );
}
