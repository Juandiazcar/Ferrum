//! Images under and over the text of a row (`docs/01` FR-TERM-012, FR-TERM-013). The caller lends
//! the pixels; a strip of one is scaled and blended straight into the target, so painting it
//! allocates nothing.

use super::cell::Cell;
use super::row::Context;
use crate::color::Rgb;
use crate::target::Rect;

/// The pixels of an image: premultiplied RGBA bytes, row by row. Pixels past the end of `pixels`
/// are not drawn.
#[derive(Debug, Clone, Copy)]
pub struct Picture<'a> {
    /// The pixels.
    pub pixels: &'a [u8],
    /// Pixels in a row and rows held.
    pub size: (u32, u32),
    /// The size [`ImageStrip::source`] refers to: another one when the pixels were scaled down.
    pub original: (u32, u32),
    /// Drawn paler than it is; `None`: as it is.
    pub fade: Option<Fade>,
}

/// Mixes the colors of an image with another one, as a pane does whose program ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Fade {
    /// The other color.
    pub toward: Rgb,
    /// How much of the image's own stays, in percent.
    pub percent: u8,
}

impl Fade {
    /// The premultiplied `pixel`, mixed; as opaque as before.
    fn of(self, [red, green, blue, alpha]: [u8; 4]) -> [u8; 4] {
        let [_, r, g, b] = self.toward.pixel().to_be_bytes();
        let own = u32::from(self.percent.min(100));
        let mix = |channel: u8, other: u8| {
            let other = u32::from(other) * u32::from(alpha) / 255;
            let mixed = (u32::from(channel) * own + other * (100 - own) + 50) / 100;
            // INVARIANT: a weighted mean of two bytes is a byte.
            u8::try_from(mixed).unwrap_or(u8::MAX)
        };
        [mix(red, r), mix(green, g), mix(blue, b), alpha]
    }
}

/// What an image is drawn over, and what over it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ImageLayer {
    /// Under the text and under every background but the grid's own.
    Backdrop,
    /// Over the backgrounds and under the text; highlights, the selection and the block cursor
    /// cover it.
    UnderText,
    /// Over the text, but only on the cells that say so ([`Cell::has_image`]); highlights, the
    /// selection and the block cursor cover it.
    ImageCells,
    /// Over the text.
    OverText,
}

/// The part of an image on one row of cells.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct ImageStrip {
    /// Tells the images of a pane apart: other pixels, another number.
    pub image: u32,
    /// Pixels from the left edge of the grid to the left edge of the image.
    pub left: i64,
    /// Pixels from the top edge of the image down to the top edge of the row.
    pub top: i64,
    /// Width and height the image is drawn at.
    pub size: (u32, u32),
    /// The part of the image drawn: x, y, width, height, in pixels of [`Picture::original`].
    pub source: [u32; 4],
    /// The columns it may cover: the first one and the one after the last.
    pub columns: (u16, u16),
    /// The layer.
    pub layer: ImageLayer,
}

impl ImageLayer {
    /// Whether it is drawn after the text of its row.
    pub(super) fn is_over_text(self) -> bool {
        matches!(self, Self::ImageCells | Self::OverText)
    }
}

/// Draws `strip` on row `y` where `layer` lets it show; `cell` reads the cells of the row.
pub(super) fn draw(
    cx: &mut Context<'_, '_>,
    y: u16,
    cell: &impl Fn(u16) -> Cell,
    (strip, picture): (&ImageStrip, Picture<'_>),
) {
    let is_shown = |cx: &Context<'_, '_>, col: u16| {
        let Some(&(_, bg)) = cx.colors.get(usize::from(col)) else { return false };
        match strip.layer {
            // shortcut: a background set to the very color of the default one counts as the
            // default, tell them apart if a program ever depends on it.
            ImageLayer::Backdrop => bg == cx.grid.background,
            ImageLayer::UnderText => bg == cell(col).bg,
            ImageLayer::ImageCells => cell(col).has_image && bg == cell(col).bg,
            ImageLayer::OverText => true,
        }
    };
    let end = strip.columns.1.min(cx.grid.cols);
    let mut col = strip.columns.0;
    while col < end {
        let from = col;
        while col < end && is_shown(cx, col) {
            col = col.saturating_add(1);
        }
        if col > from {
            blend(cx, y, (from, col), (strip, picture));
        }
        col = col.saturating_add(1);
    }
}

/// Blends the pixels of `strip` over the columns `from..to` of row `y`.
fn blend(
    cx: &mut Context<'_, '_>,
    y: u16,
    (from, to): (u16, u16),
    (strip, picture): (&ImageStrip, Picture<'_>),
) {
    let first = cx.grid.cell_rect(from, y);
    let cells =
        Rect { width: u32::from(to.saturating_sub(from)).saturating_mul(first.width), ..first };
    let area = cells.intersect(&cx.clip);
    // The image's pixels on the axes of the target.
    let left = i64::from(cx.grid.x).saturating_add(strip.left);
    let start = left.max(i64::from(area.x));
    let end = left.saturating_add(i64::from(strip.size.0)).min(i64::from(area.right()));
    let (Ok(x), Ok(width)) = (u32::try_from(start), u32::try_from(end.saturating_sub(start)))
    else {
        return;
    };
    let [source_x, source_y, source_width, source_height] = strip.source;
    let across =
        Scale::new((source_x, source_width), strip.size.0, (picture.size.0, picture.original.0));
    let down =
        Scale::new((source_y, source_height), strip.size.1, (picture.size.1, picture.original.1));
    for line in area.y..area.bottom() {
        let row = strip.top.saturating_add(i64::from(line.saturating_sub(first.y)));
        let Some(row) = u32::try_from(row).ok().filter(|&row| row < strip.size.1) else { continue };
        let Some(pixels) = picture.row(down.at(row)) else { continue };
        let Some(span) = cx.target.span_mut(line, x, width) else { continue };
        let skipped = u32::try_from(start.saturating_sub(left)).unwrap_or(u32::MAX);
        for (column, pixel) in (skipped..).zip(span) {
            if let Some(over) = pixels.get(across.at(column)) {
                let over = picture.fade.map_or(*over, |fade| fade.of(*over));
                *pixel = blended(over, *pixel);
            }
        }
    }
}

impl<'a> Picture<'a> {
    fn row(&self, y: usize) -> Option<&'a [[u8; 4]]> {
        let width = usize::try_from(self.size.0).ok()?;
        let start = y.checked_mul(width)?;
        self.pixels.as_chunks().0.get(start..start.checked_add(width)?)
    }
}

/// Which pixel of an image a pixel on the screen shows: the nearest one.
// shortcut: no filter, so an image shown at another size than its own looks coarse; interpolate
// here if that is noticed.
struct Scale {
    /// Of screen pixel 0 (its middle), and from one to the next: fixed point.
    base: u64,
    step: u64,
}

/// Bits of a [`Scale`] below the point. The sides of an image fit 24 bits (`ferrum-vt` allows
/// 10 000 pixels), so nothing saturates.
const FRACTION: u32 = 20;

impl Scale {
    /// `source` (start and length, in pixels of an image `of.1` long) is drawn `drawn` pixels long
    /// from an image that holds `of.0` pixels.
    fn new(source: (u32, u32), drawn: u32, of: (u32, u32)) -> Self {
        let held = |length: u64| length.saturating_mul(u64::from(of.0)) / u64::from(of.1.max(1));
        let length = held(u64::from(source.1) << FRACTION);
        let step = length / u64::from(drawn.max(1));
        Self { base: held(u64::from(source.0) << FRACTION).saturating_add(step / 2), step }
    }

    fn at(&self, pixel: u32) -> usize {
        let at = self.step.saturating_mul(u64::from(pixel)).saturating_add(self.base) >> FRACTION;
        usize::try_from(at).unwrap_or(usize::MAX)
    }
}

/// The premultiplied `over` on the opaque pixel `under`.
fn blended([red, green, blue, alpha]: [u8; 4], under: u32) -> u32 {
    if alpha == 0 {
        return under;
    }
    let [_, r, g, b] = under.to_be_bytes();
    let rest = 255 - u32::from(alpha);
    let mix =
        |over: u8, under: u8| (u32::from(over) + (u32::from(under) * rest + 127) / 255).min(255);
    mix(red, r) << 16 | mix(green, g) << 8 | mix(blue, b)
}

#[cfg(test)]
mod tests;
