//! Chrome painter helpers: rounded rectangles and shadows as cached tiles (`docs/02` §6,
//! ADR 0025 decision 1).
//!
//! A tile is drawn once with `tiny-skia` (shadows are then blurred) at the smallest size that
//! holds its corners and one middle row and column, and kept by the caller. Drawing it at any
//! size is a nine-slice composite: the corners as they are, the middle row and column repeated
//! along the edges, the center pixel over the inside. No `tiny-skia` call runs while painting a
//! frame (ADR 0025 consequences), and drawing allocates nothing. Sizes, radii, colors and blur
//! come from the caller (the theme's design tokens, `docs/09` §9).

mod blur;

use tiny_skia::{FillRule, Paint, PathBuilder, Pixmap, Stroke, Transform};

use crate::blit::{Kernel, Shape, blend_color_pixel};
use crate::color::Rgb;
use crate::error::RenderError;
use crate::font::metrics::{f32_from, to_px};
use crate::target::{Rect, Target};

/// Largest tile side in pixels. A tile only holds two corners and one pixel between them, so
/// 1 024 allows corner radius plus border or blur of 511 px, far beyond any widget of a
/// 1440×900 window (`docs/09` uses 6 px), while one tile stays under 4 MiB.
pub const MAX_TILE_SIDE: u32 = 1024;

/// Cubic Bézier control distance that approximates a quarter circle: 4/3 × (√2 − 1).
const KAPPA: f32 = 0.552_284_8;

/// A rounded rectangle, optionally bordered.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RoundedRect {
    /// Corner radius in pixels.
    pub radius: f32,
    /// Fill color.
    pub fill: Rgb,
    /// Border drawn inside the edge.
    pub border: Option<Border>,
}

/// A border line.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Border {
    /// Line color.
    pub color: Rgb,
    /// Line width in pixels.
    pub width: f32,
}

/// The shadow of a rounded rectangle.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Shadow {
    /// Corner radius of the shadowed shape, in pixels.
    pub radius: u32,
    /// How far the shadow fades out beyond the shape, in pixels.
    pub blur: u32,
    /// Shadow color.
    pub color: Rgb,
    /// Opacity where the shadow is solid (255 opaque).
    pub alpha: u8,
}

impl Shadow {
    /// Where this shadow's tile goes for a shape at `shape` moved by `offset`: left and top edge
    /// (negative past the target's edge), width and height.
    fn extent(&self, shape: Rect, offset: (i32, i32)) -> ((i64, i64), (u32, u32)) {
        let blur = i64::from(self.blur);
        let left = i64::from(shape.x) + i64::from(offset.0) - blur;
        let top = i64::from(shape.y) + i64::from(offset.1) - blur;
        let grow = |len: u32| len.saturating_add(self.blur.saturating_mul(2));
        ((left, top), (grow(shape.width), grow(shape.height)))
    }

    /// The pixels this shadow covers for a shape at `shape` moved by `offset` (the damage to
    /// report): clipped at the top and left edges of the coordinate space, never moved.
    pub fn bounds(&self, shape: Rect, offset: (i32, i32)) -> Rect {
        let ((left, top), (width, height)) = self.extent(shape, offset);
        let clip = |start: i64, len: u32| {
            let end = (start + i64::from(len)).clamp(0, i64::from(u32::MAX));
            let start = start.clamp(0, end);
            (u32::try_from(start).unwrap_or(u32::MAX), u32::try_from(end - start).unwrap_or(0))
        };
        let ((x, width), (y, height)) = (clip(left, width), clip(top, height));
        Rect::new(x, y, width, height)
    }

    /// Draws `tile` (made by [`Tile::shadow`] from this shadow) under a shape at `shape` moved
    /// by `offset`; the part past the target's edges is clipped.
    pub fn draw(&self, tile: &Tile, target: &mut Target<'_>, shape: Rect, offset: (i32, i32)) {
        let (origin, size) = self.extent(shape, offset);
        tile.draw_at(target, origin, size);
    }
}

/// A premultiplied image drawn by nine-slicing.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Tile {
    /// Side of the square tile.
    side: u32,
    /// Width of each corner; the pixel row and column after it are the repeated middle.
    corner: u32,
    /// Premultiplied `0xAARRGGBB`, row after row.
    pixels: Vec<u32>,
}

impl Tile {
    /// The tile of `style`.
    ///
    /// # Errors
    ///
    /// [`RenderError::InvalidTileSize`] for a negative or non-finite radius or border width, or
    /// one that makes the tile larger than [`MAX_TILE_SIDE`].
    pub fn rounded_rect(style: &RoundedRect) -> Result<Self, RenderError> {
        let border = style.border.map_or(0.0, |border| border.width);
        let valid = |value: f32| value.is_finite() && value >= 0.0;
        if !valid(style.radius) || !valid(border) {
            return Err(RenderError::InvalidTileSize);
        }
        let corner = to_px((style.radius + border).ceil());
        let side = tile_side(corner)?;
        let mut pixmap = Pixmap::new(side, side).ok_or(RenderError::InvalidTileSize)?;
        let extent = f32_from(side);
        let outer = rounded_path(0.0, extent, style.radius).ok_or(RenderError::InvalidTileSize)?;
        pixmap.fill_path(
            &outer,
            &paint(style.fill),
            FillRule::Winding,
            Transform::identity(),
            None,
        );
        if let Some(line) = style.border.filter(|line| line.width > 0.0) {
            stroke_border(&mut pixmap, line, style.radius);
        }
        Ok(Self {
            side,
            corner,
            pixels: pixmap
                .pixels()
                .iter()
                .map(|pixel| argb(pixel.red(), pixel.green(), pixel.blue(), pixel.alpha()))
                .collect(),
        })
    }

    /// The tile of `shadow`: its rounded shape inset by the blur, blurred, in the shadow color.
    ///
    /// # Errors
    ///
    /// [`RenderError::InvalidTileSize`] when radius and blur make the tile larger than
    /// [`MAX_TILE_SIDE`].
    pub fn shadow(shadow: &Shadow) -> Result<Self, RenderError> {
        // The shape's straight middle is two blurs long, so the repeated middle is solid.
        let corner = shadow.radius.saturating_add(shadow.blur.saturating_mul(2));
        let side = tile_side(corner)?;
        let mut pixmap = Pixmap::new(side, side).ok_or(RenderError::InvalidTileSize)?;
        let (inset, extent) = (f32_from(shadow.blur), f32_from(side - shadow.blur));
        let shape = rounded_path(inset, extent, f32_from(shadow.radius))
            .ok_or(RenderError::InvalidTileSize)?;
        pixmap.fill_path(
            &shape,
            &paint(Rgb::BLACK),
            FillRule::Winding,
            Transform::identity(),
            None,
        );
        let mut alpha: Vec<u8> = pixmap.pixels().iter().map(|pixel| pixel.alpha()).collect();
        blur::blur(&mut alpha, side, shadow.blur);
        let [_, red, green, blue] = shadow.color.pixel().to_be_bytes();
        let pixels = alpha
            .iter()
            .map(|&coverage| {
                let a = scale(coverage, shadow.alpha);
                argb(scale(red, a), scale(green, a), scale(blue, a), a)
            })
            .collect();
        Ok(Self { side, corner, pixels })
    }

    /// Bytes of pixels the tile holds.
    pub fn bytes(&self) -> usize {
        self.pixels.len() * size_of::<u32>()
    }

    /// Composites the tile over `rect` of `target` (clipped), stretched by nine-slicing. A
    /// rectangle smaller than the two corners shows the corners cut at the middle.
    pub fn draw(&self, target: &mut Target<'_>, rect: Rect) {
        self.draw_at(target, (i64::from(rect.x), i64::from(rect.y)), (rect.width, rect.height));
    }

    /// [`Tile::draw`] over the `width × height` rectangle whose top-left corner is `origin`
    /// (which may lie before the target's edges).
    fn draw_at(&self, target: &mut Target<'_>, origin: (i64, i64), (width, height): (u32, u32)) {
        let kernel = Kernel::detect();
        let (left, top) = origin;
        let visible = |start: i64, len: u32, size: u32| {
            (start.max(0), (start + i64::from(len)).min(i64::from(size)))
        };
        let (x0, x1) = visible(left, width, target.width());
        let (y0, y1) = visible(top, height, target.height());
        if x1 <= x0 || y1 <= y0 {
            return;
        }
        let side = usize::try_from(self.side).unwrap_or(0);
        let middle = usize::try_from(self.corner).unwrap_or(0);
        let columns = self.spans(left, width, (x0, x1));
        for y in y0..y1 {
            let (Ok(y), Ok(offset)) = (u32::try_from(y), u32::try_from(y - top)) else { continue };
            let row = usize::try_from(self.source(offset, height)).unwrap_or(0);
            for &(x, len, column) in &columns {
                let Some(dst) = target.span_mut(y, x, len) else { continue };
                if let Some(column) = column {
                    let start = row.saturating_mul(side).saturating_add(column);
                    let end = start.saturating_add(dst.len());
                    if let Some(src) = self.pixels.get(start..end) {
                        let width = dst.len();
                        let shape = Shape { width, rows: 1, dst_stride: width, src_stride: width };
                        kernel.blend_color_rect(dst, src, shape);
                    }
                } else {
                    let index = row.saturating_mul(side).saturating_add(middle);
                    let color = self.pixels.get(index).copied().unwrap_or(0);
                    for pixel in dst.iter_mut() {
                        *pixel = blend_color_pixel(*pixel, color);
                    }
                }
            }
        }
    }

    /// How many pixels of a `len`-long side come from the start corner and from the end one.
    fn ends(&self, len: u32) -> (u32, u32) {
        let head = self.corner.min(len.div_ceil(2));
        (head, self.corner.min(len.saturating_sub(head)))
    }

    /// The tile row (or column) drawn at `offset` of a side `len` long.
    fn source(&self, offset: u32, len: u32) -> u32 {
        let (head, tail) = self.ends(len);
        if offset < head {
            offset
        } else if offset >= len.saturating_sub(tail) {
            self.side.saturating_sub(len.saturating_sub(offset))
        } else {
            self.corner
        }
    }

    /// The three column spans of a row (start corner, stretched middle, end corner) of a side
    /// `total` long from `start`, clipped to `lo..hi`: target x, length, and the tile column of
    /// the first pixel (`None` for the middle, one repeated color).
    fn spans(
        &self,
        start: i64,
        total: u32,
        (lo, hi): (i64, i64),
    ) -> [(u32, u32, Option<usize>); 3] {
        let (head, tail) = self.ends(total);
        let end = total.saturating_sub(tail);
        let parts = [(0, head, true), (head, end, false), (end, total, true)];
        parts.map(|(from, to, copied)| {
            let x0 = (start + i64::from(from)).max(lo);
            let x1 = (start + i64::from(to)).min(hi);
            let offset = u32::try_from(x0 - start).unwrap_or(0);
            let column = copied.then(|| usize::try_from(self.source(offset, total)).unwrap_or(0));
            let x = u32::try_from(x0).unwrap_or(u32::MAX);
            (x, u32::try_from(x1 - x0).unwrap_or(0), column)
        })
    }
}

/// Strokes `line` inside the edge of the square `pixmap`, following corners of `radius`.
fn stroke_border(pixmap: &mut Pixmap, line: Border, radius: f32) {
    let half = line.width / 2.0;
    let extent = f32_from(pixmap.width()) - half;
    let stroke = Stroke { width: line.width, ..Stroke::default() };
    if let Some(inner) = rounded_path(half, extent, (radius - half).max(0.0)) {
        pixmap.stroke_path(&inner, &paint(line.color), &stroke, Transform::identity(), None);
    }
}

/// The side of a tile with corners of `corner` pixels: two corners and the middle pixel.
fn tile_side(corner: u32) -> Result<u32, RenderError> {
    corner
        .checked_mul(2)
        .and_then(|both| both.checked_add(1))
        .filter(|&side| side <= MAX_TILE_SIDE)
        .ok_or(RenderError::InvalidTileSize)
}

/// A rounded square from `from` to `to` on both axes with corners of `radius`.
fn rounded_path(from: f32, to: f32, radius: f32) -> Option<tiny_skia::Path> {
    let radius = radius.min((to - from) / 2.0).max(0.0);
    let handle = radius * (1.0 - KAPPA);
    let mut path = PathBuilder::new();
    path.move_to(from + radius, from);
    path.line_to(to - radius, from);
    path.cubic_to(to - handle, from, to, from + handle, to, from + radius);
    path.line_to(to, to - radius);
    path.cubic_to(to, to - handle, to - handle, to, to - radius, to);
    path.line_to(from + radius, to);
    path.cubic_to(from + handle, to, from, to - handle, from, to - radius);
    path.line_to(from, from + radius);
    path.cubic_to(from, from + handle, from + handle, from, from + radius, from);
    path.close();
    path.finish()
}

fn paint(color: Rgb) -> Paint<'static> {
    let [_, red, green, blue] = color.pixel().to_be_bytes();
    let mut paint = Paint::default();
    paint.set_color_rgba8(red, green, blue, u8::MAX);
    paint.anti_alias = true;
    paint
}

/// Premultiplied channels as `0xAARRGGBB`.
fn argb(red: u8, green: u8, blue: u8, alpha: u8) -> u32 {
    u32::from_be_bytes([alpha, red, green, blue])
}

/// `value × factor / 255`, rounded.
fn scale(value: u8, factor: u8) -> u8 {
    let t = u32::from(value) * u32::from(factor) + 128;
    u8::try_from((t + (t >> 8)) >> 8).unwrap_or(u8::MAX)
}

#[cfg(test)]
mod tests;
