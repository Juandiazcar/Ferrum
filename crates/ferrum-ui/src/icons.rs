//! The UI glyph set, drawn in code on the pixel grid (`assets/icons/README.md`): window controls,
//! disclosure arrows, the settings and the app mark. Drawing them from rectangles keeps them crisp at every
//! scale and needs no glyph outside the embedded font's subset (a missing glyph would start a
//! system font scan, `docs/07` §5).

use ferrum_render::{Rect, Rgb, Target};

/// The smallest control glyph that still shows its shape, in physical pixels.
const MIN_CONTROL_SIDE: u32 = 3;
/// The smallest disclosure arrow, in physical pixels.
const MIN_ARROW_SIDE: u32 = 2;
/// The app mark's grid: eight units a side (`docs/spec/docs/design/brand.md`).
const MARK_UNITS: u32 = 8;

/// The size of a line glyph in physical pixels: its square's side and its stroke.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Pen {
    /// Side of the glyph's square (`appearance.chrome.control_glyph` or `disclosure_arrow`).
    pub side: u32,
    /// Stroke width.
    pub line: u32,
}

/// A square of logical side `side` centered in `around`.
fn centered(around: Rect, side: u32) -> Rect {
    Rect::new(
        around.x.saturating_add(around.width.saturating_sub(side) / 2),
        around.y.saturating_add(around.height.saturating_sub(side) / 2),
        side,
        side,
    )
}

/// The window control glyphs.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ControlGlyph {
    /// A horizontal line.
    Minimize,
    /// A square outline.
    Maximize,
    /// Two overlapping square outlines (the window is maximized).
    Restore,
    /// A diagonal cross.
    Close,
}

/// Draws a window control glyph centered in `around`.
pub fn control(target: &mut Target<'_>, around: Rect, glyph: ControlGlyph, color: Rgb, pen: Pen) {
    // A glyph never outgrows its area (which also bounds the loops below).
    let side = pen.side.min(around.width).min(around.height).max(MIN_CONTROL_SIDE);
    let line = pen.line.clamp(1, side);
    let square = centered(around, side);
    match glyph {
        ControlGlyph::Minimize => {
            let y = square.y.saturating_add(side / 2);
            target.fill(Rect::new(square.x, y, side, line), color);
        }
        ControlGlyph::Maximize => outline(target, square, line, color),
        ControlGlyph::Restore => {
            let offset = side / 4;
            let inner = side.saturating_sub(offset);
            let back = Rect::new(square.x.saturating_add(offset), square.y, inner, inner);
            let front = Rect::new(square.x, square.y.saturating_add(offset), inner, inner);
            // The back square shows only its top and right edges, above and right of the front.
            target.fill(Rect { height: line, ..back }, color);
            target.fill(Rect { x: back.right().saturating_sub(line), width: line, ..back }, color);
            outline(target, front, line, color);
        }
        ControlGlyph::Close => {
            for step in 0..side.saturating_sub(line.saturating_sub(1)) {
                let x = square.x.saturating_add(step);
                target.fill(Rect::new(x, square.y.saturating_add(step), line, line), color);
                let y = square.bottom().saturating_sub(line).saturating_sub(step);
                target.fill(Rect::new(x, y, line, line), color);
            }
        }
    }
}

/// The outline of `rect`, `line` pixels thick.
pub fn outline(target: &mut Target<'_>, rect: Rect, line: u32, color: Rgb) {
    let line = line.min(rect.width).min(rect.height);
    target.fill(Rect { height: line, ..rect }, color);
    target.fill(Rect { y: rect.bottom().saturating_sub(line), height: line, ..rect }, color);
    target.fill(Rect { width: line, ..rect }, color);
    target.fill(Rect { x: rect.right().saturating_sub(line), width: line, ..rect }, color);
}

/// Whether a disclosure arrow points at the content (expanded) or to the side (collapsed).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Disclosure {
    /// ▾ the group is open.
    Expanded,
    /// ▸ the group is collapsed.
    Collapsed,
}

/// Draws a disclosure arrow of physical side `side` centered in `around`.
pub fn disclosure(target: &mut Target<'_>, around: Rect, state: Disclosure, color: Rgb, side: u32) {
    let side = side.min(around.width).min(around.height).max(MIN_ARROW_SIDE);
    let square = centered(around, side);
    let half = side / 2;
    for step in 0..half {
        let length = side.saturating_sub(step.saturating_mul(2));
        let rect = match state {
            Disclosure::Expanded => {
                let y = square.y.saturating_add(half / 2).saturating_add(step);
                Rect::new(square.x.saturating_add(step), y, length, 1)
            }
            Disclosure::Collapsed => {
                let x = square.x.saturating_add(half / 2).saturating_add(step);
                Rect::new(x, square.y.saturating_add(step), 1, length)
            }
        };
        target.fill(rect, color);
    }
}

/// Draws the settings glyph centered in `around`: three sliders, each a line with its knob.
pub fn settings(target: &mut Target<'_>, around: Rect, color: Rgb, pen: Pen) {
    let side = pen.side.min(around.width).min(around.height).max(MIN_CONTROL_SIDE);
    let line = pen.line.clamp(1, side);
    let square = centered(around, side);
    let third = side / 3;
    let knob = line.saturating_mul(3).min(third.max(1));
    for (row, knob_at) in (0..3).zip([2, 1, 2]) {
        let middle = third.saturating_mul(row).saturating_add(third / 2);
        let slot = Rect::new(square.x, square.y.saturating_add(middle), side, line);
        target.fill(slot, color);
        let x = square.x.saturating_add(side.saturating_mul(knob_at) / 4);
        let y = slot.y.saturating_sub(knob.saturating_sub(line) / 2).max(square.y);
        target.fill(Rect::new(x, y, line, knob), color);
    }
}

/// A step arrow (the search bar's).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Arrow {
    /// Up: the one before.
    Up,
    /// Down: the one after.
    Down,
}

/// The square of physical side `side` in the middle of `around` for an [`arrow`], no larger than
/// it.
pub fn arrow_in(around: Rect, side: u32) -> Rect {
    centered(around, side.min(around.width).min(around.height).max(MIN_ARROW_SIDE))
}

/// Draws a step arrow that fills `square`: a triangle, like the disclosure arrows.
pub fn arrow(target: &mut Target<'_>, square: Rect, arrow: Arrow, color: Rgb) {
    let side = square.width;
    let half = side / 2;
    for step in 0..half {
        let row = match arrow {
            Arrow::Up => half.saturating_sub(1).saturating_sub(step),
            Arrow::Down => step,
        };
        let y = square.y.saturating_add(half / 2).saturating_add(row);
        let length = side.saturating_sub(step.saturating_mul(2));
        target.fill(Rect::new(square.x.saturating_add(step), y, length, 1), color);
    }
}

/// Draws the app mark (`docs/spec/docs/design/brand.md`): a rust "F" of three rectangles with a
/// light block cursor after it, in a square of `side` physical pixels at `origin`.
pub fn app_mark(target: &mut Target<'_>, origin: (u32, u32), side: u32, rust: Rgb, cursor: Rgb) {
    let unit = (side / MARK_UNITS).max(1);
    let (x, y) = origin;
    let at = |dx: u32, dy: u32, w: u32, h: u32| {
        Rect::new(
            x.saturating_add(dx.saturating_mul(unit)),
            y.saturating_add(dy.saturating_mul(unit)),
            w.saturating_mul(unit),
            h.saturating_mul(unit),
        )
    };
    target.fill(at(1, 1, 2, 6), rust);
    target.fill(at(3, 1, 3, 2), rust);
    target.fill(at(3, 4, 2, 1), rust);
    target.fill(at(6, 5, 1, 2), cursor);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn draw(paint: impl FnOnce(&mut Target<'_>)) -> Vec<u32> {
        let mut pixels = vec![0; 32 * 32];
        let mut target = Target::new(&mut pixels, 32, 32).unwrap();
        paint(&mut target);
        pixels
    }

    fn lit(pixels: &[u32]) -> usize {
        pixels.iter().filter(|&&p| p != 0).count()
    }

    #[test]
    fn glyphs_stay_inside_their_area_at_any_scale() {
        let white = Rgb::new(255, 255, 255);
        for factor in [0.5, 1.0, 1.25, 2.0, 3.0] {
            let scale = crate::geometry::Scale::new(factor).unwrap();
            let pen = Pen { side: scale.px(10), line: scale.line(1) };
            for glyph in [
                ControlGlyph::Minimize,
                ControlGlyph::Maximize,
                ControlGlyph::Restore,
                ControlGlyph::Close,
            ] {
                let pixels = draw(|t| control(t, Rect::new(0, 0, 32, 32), glyph, white, pen));
                assert!(lit(&pixels) > 0, "{glyph:?} at {factor}");
            }
            let pixels = draw(|t| settings(t, Rect::new(0, 0, 32, 32), white, pen));
            assert!(lit(&pixels) > 0, "settings at {factor}");
            for state in [Disclosure::Expanded, Disclosure::Collapsed] {
                let pixels =
                    draw(|t| disclosure(t, Rect::new(0, 0, 32, 32), state, white, scale.px(8)));
                assert!(lit(&pixels) > 0);
            }
        }
        let one = Pen { side: 10, line: 1 };
        let tiny = draw(|t| control(t, Rect::new(0, 0, 1, 1), ControlGlyph::Close, white, one));
        assert!(lit(&tiny) <= 32 * 32);
        // Huge sizes saturate instead of overflowing (B-14).
        let huge = Pen { side: u32::MAX, line: u32::MAX };
        for glyph in [ControlGlyph::Restore, ControlGlyph::Close] {
            draw(|t| control(t, Rect::new(0, 0, 32, 32), glyph, white, huge));
        }
        draw(|t| app_mark(t, (0, 0), u32::MAX, white, white));
    }

    #[test]
    fn the_up_arrow_is_the_down_arrow_mirrored() {
        let white = Rgb::new(255, 255, 255);
        let at = |which| draw(|t| arrow(t, arrow_in(Rect::new(0, 0, 32, 32), 8), which, white));
        let (up, down) = (at(Arrow::Up), at(Arrow::Down));
        let rows = |pixels: &[u32]| {
            pixels.chunks(32).map(lit).filter(|count| *count > 0).collect::<Vec<_>>()
        };
        assert_eq!(rows(&down), [8, 6, 4, 2]);
        assert_eq!(rows(&up), [2, 4, 6, 8]);
    }

    #[test]
    fn the_close_cross_is_symmetric() {
        let white = Rgb::new(255, 255, 255);
        let pen = Pen { side: 10, line: 1 };
        let pixels = draw(|t| control(t, Rect::new(0, 0, 32, 32), ControlGlyph::Close, white, pen));
        for y in 0..32 {
            for x in 0..32 {
                assert_eq!(pixels[y * 32 + x], pixels[y * 32 + (31 - x)], "({x}, {y})");
            }
        }
    }
}
