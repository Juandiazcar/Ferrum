//! Logical and physical pixels (`FR-UI-013`).
//!
//! Widgets are specified in logical pixels (`docs/09`); the window's scale factor (`HiDPI`,
//! fractional included) times the UI scale setting turns them into the physical pixels of the
//! window buffer. All geometry saturates: a 1×1 or a 10 000×10 000 window never overflows
//! (`docs/05` §13).

use ferrum_render::Rect;

/// Physical pixels per logical pixel: finite and positive.
#[derive(Debug, Clone, Copy, PartialEq, PartialOrd)]
pub struct Scale(f32);

impl Scale {
    /// Scale 1.0.
    pub const ONE: Self = Self(1.0);

    /// `factor` if it is finite and positive.
    ///
    /// ```
    /// use ferrum_ui::Scale;
    /// assert!(Scale::new(1.5).is_some());
    /// assert!(Scale::new(0.0).is_none() && Scale::new(f32::NAN).is_none());
    /// ```
    pub fn new(factor: f32) -> Option<Self> {
        (factor.is_finite() && factor > 0.0).then_some(Self(factor))
    }

    /// The window's `HiDPI` factor times the UI scale in percent (`docs/09` §11).
    pub fn of_window(scale_factor: f64, ui_scale_percent: u16) -> Self {
        #[allow(clippy::cast_possible_truncation, reason = "scale factors are small numbers")]
        let factor = scale_factor as f32 * f32::from(ui_scale_percent) / PERCENT;
        Self::new(factor).unwrap_or(Self::ONE)
    }

    /// The factor.
    pub fn get(self) -> f32 {
        self.0
    }

    /// `logical` pixels in physical pixels, rounded, saturated to `u32`.
    pub fn px(self, logical: u32) -> u32 {
        #[allow(clippy::cast_precision_loss, reason = "logical sizes are far below 2^24")]
        let physical = (logical as f32 * self.0).round();
        // `as` saturates a float to the integer range (NaN is 0).
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss, reason = "saturating")]
        let pixels = physical as u32;
        pixels
    }

    /// Like [`px`](Self::px), but at least one physical pixel: hairlines stay visible.
    pub fn line(self, logical: u32) -> u32 {
        self.px(logical).max(1)
    }
}

/// Percent in a whole.
const PERCENT: f32 = 100.0;

/// A point in physical pixels of the window.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub struct Point {
    /// From the left edge.
    pub x: u32,
    /// From the top edge.
    pub y: u32,
}

impl Point {
    /// The point (`x`, `y`).
    pub const fn new(x: u32, y: u32) -> Self {
        Self { x, y }
    }

    /// A pointer position as the windowing system reports it (may be negative or fractional
    /// while a drag leaves the window), saturated to the `u32` range: negative coordinates become
    /// 0; points past the window stay past it and hit no region.
    pub fn from_f64(x: f64, y: f64) -> Self {
        // `as` saturates: negative and NaN become 0.
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss, reason = "saturating")]
        let point = Self { x: x as u32, y: y as u32 };
        point
    }

    /// Whether the point lies inside `rect`.
    pub fn is_in(self, rect: Rect) -> bool {
        self.x >= rect.x && self.x < rect.right() && self.y >= rect.y && self.y < rect.bottom()
    }
}

/// `rect` shrunk by `dx` on the left and right and `dy` on the top and bottom.
pub fn inset(rect: Rect, dx: u32, dy: u32) -> Rect {
    Rect::new(
        rect.x.saturating_add(dx),
        rect.y.saturating_add(dy),
        rect.width.saturating_sub(dx.saturating_mul(2)),
        rect.height.saturating_sub(dy.saturating_mul(2)),
    )
}

/// The top `height` pixels of `rect` and the rest below.
pub fn split_top(rect: Rect, height: u32) -> (Rect, Rect) {
    let height = height.min(rect.height);
    let top = Rect { height, ..rect };
    let below = Rect { y: rect.y.saturating_add(height), height: rect.height - height, ..rect };
    (top, below)
}

/// The bottom `height` pixels of `rect` and the rest above.
pub fn split_bottom(rect: Rect, height: u32) -> (Rect, Rect) {
    let height = height.min(rect.height);
    let above = Rect { height: rect.height - height, ..rect };
    let bottom = Rect { y: rect.y.saturating_add(above.height), height, ..rect };
    (bottom, above)
}

/// The left `width` pixels of `rect` and the rest on the right.
pub fn split_left(rect: Rect, width: u32) -> (Rect, Rect) {
    let width = width.min(rect.width);
    let left = Rect { width, ..rect };
    let right = Rect { x: rect.x.saturating_add(width), width: rect.width - width, ..rect };
    (left, right)
}

/// The right `width` pixels of `rect` and the rest on the left.
pub fn split_right(rect: Rect, width: u32) -> (Rect, Rect) {
    let width = width.min(rect.width);
    let left = Rect { width: rect.width - width, ..rect };
    let right = Rect { x: rect.x.saturating_add(left.width), width, ..rect };
    (right, left)
}

/// A rectangle of `width`×`height` centered vertically in `rect`, starting at its left edge.
pub fn center_y(rect: Rect, height: u32) -> Rect {
    let height = height.min(rect.height);
    Rect { y: rect.y.saturating_add((rect.height - height) / 2), height, ..rect }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scale_rounds_and_saturates() {
        let scale = Scale::new(1.5).unwrap();
        assert_eq!(scale.px(10), 15);
        assert_eq!(scale.px(3), 5, "4.5 rounds away from zero");
        assert_eq!(Scale::new(1e30).unwrap().px(u32::MAX), u32::MAX);
        assert_eq!(Scale::new(0.25).unwrap().line(1), 1, "hairlines stay one pixel");
        assert_eq!(Scale::of_window(2.0, 150).get(), 3.0);
        assert_eq!(Scale::of_window(f64::NAN, 100), Scale::ONE);
    }

    #[test]
    fn splits_never_exceed_the_rectangle() {
        let whole = Rect::new(10, 20, 100, 50);
        let (top, rest) = split_top(whole, 80);
        assert_eq!(top, whole);
        assert_eq!(rest.height, 0);
        let (bottom, rest) = split_bottom(whole, 10);
        assert_eq!((bottom.y, bottom.height, rest.height), (60, 10, 40));
        let (left, rest) = split_left(whole, 30);
        assert_eq!((left.width, rest.x, rest.width), (30, 40, 70));
        let (right, rest) = split_right(whole, 30);
        assert_eq!((right.x, right.width, rest.width), (80, 30, 70));
        assert_eq!(inset(Rect::new(0, 0, 3, 3), 5, 5), Rect::new(5, 5, 0, 0));
        assert_eq!(center_y(whole, 10), Rect::new(10, 40, 100, 10));
    }

    #[test]
    fn pointer_positions_are_clamped() {
        assert_eq!(Point::from_f64(-5.0, 1e20), Point::new(0, u32::MAX));
        assert!(Point::new(10, 20).is_in(Rect::new(10, 20, 1, 1)));
        assert!(!Point::new(11, 20).is_in(Rect::new(10, 20, 1, 1)));
    }
}
