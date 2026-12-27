//! Rasterization with `swash`: grayscale anti-aliased coverage for text (the default), coverage
//! per color channel for LCD text (`docs/02` §6: optional, on opaque backgrounds), premultiplied
//! color for emoji.

use swash::scale::image::{Content, Image};
use swash::scale::{Render, ScaleContext, Source, StrikeWith};
use swash::zeno::{Angle, Format, Transform, Vector};
use swash::{FontRef, NormalizedCoord, TableProvider as _, tag_from_bytes};

use super::Antialias;
use super::cache::{GlyphImage, Pixels};
use crate::blit::ROW_ALIGN;
use crate::font::metrics::f32_from;
use crate::font::{Face, Fonts, Glyph, sbix};

/// Glyph pen positions are quantized to quarter pixels (the `subpixel_q` of the cache key,
/// `docs/02` §6), the step `FreeType` and Skia use for subpixel glyph positioning: a rendering
/// quality step. Cell text starts on whole pixels (step 0); shaped clusters place marks between.
pub(crate) const SUBPIXEL_STEPS: u8 = 4;

/// Synthetic italic slant: the default angle of CSS `font-style: oblique` (CSS Fonts 4, §2.3).
const OBLIQUE_DEGREES: f32 = 14.0;
/// Synthetic bold strength as a fraction of the size: `FreeType`'s `FT_GlyphSlot_Embolden` uses
/// one 24th of the em.
const EMBOLDEN_FRACTION: f32 = 1.0 / 24.0;

/// Color faces: layered outlines (`COLR`), then color bitmaps (`CBDT`, `sbix`), then outlines.
const COLOR_SOURCES: [Source; 3] =
    [Source::ColorOutline(0), Source::ColorBitmap(StrikeWith::BestFit), Source::Outline];
/// Text faces: outlines, then the face's own grayscale bitmaps.
const TEXT_SOURCES: [Source; 2] = [Source::Outline, Source::Bitmap(StrikeWith::BestFit)];

/// Where a color glyph must fit: at most `width` × `height` pixels.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Fit {
    pub(crate) width: u32,
    pub(crate) height: u32,
}

/// How a glyph is rasterized.
#[derive(Debug, Clone, Copy)]
pub(crate) struct At {
    /// Pixels per em.
    pub(crate) size: f32,
    /// The box a color glyph is fitted to.
    pub(crate) fit: Fit,
    /// Pen position within its pixel, in steps of 1/[`SUBPIXEL_STEPS`] px.
    pub(crate) subpixel: u8,
    pub(crate) antialias: Antialias,
}

/// The `swash` scaler state and its scratch image, reused for every glyph.
pub(crate) struct Rasterizer {
    context: ScaleContext,
    image: Image,
    /// Glyphs drawn, to tell that none is drawn twice.
    #[cfg(test)]
    drawn: usize,
}

impl std::fmt::Debug for Rasterizer {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Rasterizer").finish_non_exhaustive()
    }
}

impl Rasterizer {
    pub(crate) fn new() -> Self {
        Self {
            context: ScaleContext::new(),
            image: Image::new(),
            #[cfg(test)]
            drawn: 0,
        }
    }

    /// Rasterizes `glyph` as `at` says. A color glyph larger than its fit is drawn again at the
    /// size that fits, and takes the two cells of the fit. A glyph without ink gives an empty
    /// image; `None` when the face cannot be read.
    pub(crate) fn render(&mut self, fonts: &Fonts, glyph: Glyph, at: At) -> Option<GlyphImage> {
        let face = fonts.face(glyph.face)?;
        let request = Request { face, glyph, at };
        let fit = at.fit;
        if let Some(size) = fitted_size(fonts, request) {
            let at = At { size, ..at };
            let mut image = self.render_at(fonts, Request { at, ..request })?;
            image.advance = image.advance.map(|advance| advance.min(f32_from(fit.width)));
            return Some(image);
        }
        let mut image = self.render_at(fonts, request)?;
        if face.is_color() && (image.width > fit.width || image.height > fit.height) {
            let scale = ratio(fit.width, image.width).min(ratio(fit.height, image.height));
            let at = At { size: at.size * scale, ..at };
            image = self.render_at(fonts, Request { at, ..request })?;
        }
        if face.is_color() {
            image.advance = image.advance.map(|advance| advance.min(f32_from(fit.width)));
        }
        Some(image)
    }

    fn render_at(&mut self, fonts: &Fonts, request: Request<'_>) -> Option<GlyphImage> {
        let Request { face, glyph, at } = request;
        #[cfg(test)]
        {
            self.drawn += 1;
        }
        face.with_font(fonts.system(), |font| {
            // Hinting prepares a face once per size, 1 to 2 ms for one with every script, inside
            // the frame that first shows it (`docs/03` §4): only chosen faces are worth it.
            let hint = !face.is_color() && !fonts.is_found(glyph.face);
            let ok = self.scale_into(font, &request, hint);
            let advance = font.glyph_metrics(&[]).scale(at.size).advance_width(glyph.id);
            ok.then(|| convert(&self.image, advance))
        })
        .flatten()
        .flatten()
    }

    fn scale_into(&mut self, font: FontRef<'_>, request: &Request<'_>, hint: bool) -> bool {
        let Request { face, glyph, at } = *request;
        let is_color = face.is_color();
        let mut scaler = self
            .context
            .builder(font)
            .size(at.size)
            .hint(hint)
            // `swash` keeps the coordinates of the glyph before: they made a face without axes
            // another one to its hinting cache, which prepared it again (1 to 2 ms).
            .normalized_coords(NO_COORDS)
            .variations(face.weight_setting(glyph.weight))
            .build();
        let sources: &[Source] = if is_color { &COLOR_SOURCES } else { &TEXT_SOURCES };
        let mut render = Render::new(sources);
        let format = match at.antialias {
            Antialias::Grayscale => Format::Alpha,
            Antialias::Lcd => Format::Subpixel,
        };
        let _format = render.format(format);
        if at.subpixel > 0 {
            let x = f32::from(at.subpixel) / f32::from(SUBPIXEL_STEPS);
            let _offset = render.offset(Vector::new(x, 0.0));
        }
        if glyph.synth.embolden {
            let _bold = render.embolden(at.size * EMBOLDEN_FRACTION);
        }
        if glyph.synth.oblique {
            let slant = Transform::skew(Angle::from_degrees(OBLIQUE_DEGREES), Angle::ZERO);
            let _oblique = render.transform(Some(slant));
        }
        // The rasterizer only writes covered pixels: a reused buffer must start empty, or the
        // previous glyph shows through.
        self.image.clear();
        render.render_into(&mut scaler, glyph.id, &mut self.image)
    }
}

/// The size at which a color bitmap fits, when it would not at the size asked for: told from the
/// size of the bitmap, before it is decoded, so that it is decoded once.
#[allow(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "as `swash` rounds the same positive sizes, far below 2^16"
)]
fn fitted_size(fonts: &Fonts, request: Request<'_>) -> Option<f32> {
    let Request { face, glyph, at } = request;
    if !face.is_color() {
        return None;
    }
    let (width, height) = face.with_font(fonts.system(), |font| {
        // Layered outlines go first (`COLOR_SOURCES`).
        if font.table_by_tag(tag_from_bytes(b"COLR")).is_some() {
            return None;
        }
        let table = font.table_by_tag(tag_from_bytes(b"sbix"))?;
        let bitmap = sbix::bitmap(table, glyph.id, at.size as u16)?;
        let scale = at.size / f32::from(bitmap.ppem);
        let scaled = |side: u32| (f32_from(side) * scale) as u32;
        Some((scaled(bitmap.width), scaled(bitmap.height)))
    })??;
    let fit = at.fit;
    let scale = ratio(fit.width, width).min(ratio(fit.height, height));
    (width > fit.width || height > fit.height).then_some(at.size * scale)
}

/// Every axis of a face at its default.
const NO_COORDS: [NormalizedCoord; 0] = [];

/// One glyph to rasterize.
#[derive(Clone, Copy)]
struct Request<'a> {
    face: &'a Face,
    glyph: Glyph,
    at: At,
}

/// The cacheable form of `image`.
fn convert(image: &Image, advance: f32) -> Option<GlyphImage> {
    let placement = image.placement;
    let width = usize::try_from(placement.width).ok()?;
    let height = usize::try_from(placement.height).ok()?;
    if width == 0 || height == 0 {
        return Some(GlyphImage::empty(Some(advance)));
    }
    let stride = aligned(placement.width)?;
    let padded = usize::try_from(stride).ok()?;
    let area = width.checked_mul(height)?;
    let pixels = match image.content {
        Content::Mask => {
            let rows = image.data.get(..area)?.chunks_exact(width);
            Pixels::Mask(pad_rows(rows, padded, |&coverage| coverage))
        }
        Content::SubpixelMask => {
            let rgba = image.data.get(..area.checked_mul(4)?)?;
            let rows = rgba.as_chunks::<4>().0.chunks_exact(width);
            Pixels::Subpixel(pad_rows(rows, padded, |&[r, g, b, _]| {
                u32::from_be_bytes([0, r, g, b])
            }))
        }
        Content::Color => {
            let alpha = if matches!(image.source, Source::ColorBitmap(_) | Source::Bitmap(_)) {
                Alpha::Straight
            } else {
                Alpha::Premultiplied
            };
            let rgba = image.data.get(..area.checked_mul(4)?)?;
            let rows = rgba.as_chunks::<4>().0.chunks_exact(width);
            Pixels::Color(pad_rows(rows, padded, |&pixel| premultiply(pixel, alpha)))
        }
    };
    Some(GlyphImage {
        left: placement.left,
        top: placement.top,
        width: placement.width,
        height: placement.height,
        stride,
        advance: Some(advance),
        pixels,
    })
}

/// `width` rounded up to `crate::blit::ROW_ALIGN`.
pub(crate) fn aligned(width: u32) -> Option<u32> {
    Some(width.checked_add(ROW_ALIGN - 1)? / ROW_ALIGN * ROW_ALIGN)
}

/// The rows converted by `pixel`, each padded with the default (transparent) value to `stride`.
pub(crate) fn pad_rows<'a, S: 'a, T: Default + Clone>(
    rows: impl ExactSizeIterator<Item = &'a [S]>,
    stride: usize,
    pixel: impl Fn(&S) -> T,
) -> Vec<T> {
    // Exactly the image's size: the glyph cache counts capacity.
    let mut out = Vec::with_capacity(rows.len().saturating_mul(stride));
    for row in rows {
        let start = out.len();
        out.extend(row.iter().map(&pixel));
        out.resize(start.saturating_add(stride), T::default());
    }
    out
}

/// How the color channels of an RGBA image relate to its alpha. `swash` composites color outlines
/// already premultiplied; decoded bitmaps (PNG strikes) are straight alpha.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Alpha {
    Straight,
    Premultiplied,
}

/// One RGBA pixel as premultiplied `0xAARRGGBB`.
fn premultiply(rgba: [u8; 4], kind: Alpha) -> u32 {
    let [red, green, blue, alpha] = rgba;
    let scale = |channel: u8| match kind {
        Alpha::Straight => {
            let t = u32::from(channel) * u32::from(alpha) + 128;
            (t + (t >> 8)) >> 8
        }
        Alpha::Premultiplied => u32::from(channel.min(alpha)),
    };
    u32::from(alpha) << 24 | scale(red) << 16 | scale(green) << 8 | scale(blue)
}

#[allow(clippy::cast_precision_loss, reason = "glyph sides are far below 2^24")]
fn ratio(limit: u32, actual: u32) -> f32 {
    if actual == 0 { 1.0 } else { limit as f32 / actual as f32 }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::font::{Family, Presentation, TextStyle};

    fn at(antialias: Antialias) -> At {
        At { size: 26.0, fit: Fit { width: 99, height: 99 }, subpixel: 0, antialias }
    }

    /// The glyph as `swash` draws it into a fresh image, with no state from earlier glyphs.
    fn direct(fonts: &Fonts, glyph: Glyph) -> GlyphImage {
        Rasterizer::new().render(fonts, glyph, at(Antialias::Grayscale)).unwrap()
    }

    #[test]
    fn a_glyph_does_not_keep_pixels_of_the_one_before() {
        let mut fonts = Fonts::new(Family::Embedded, None).unwrap();
        let [r, a] = ['r', 'A'].map(|ch| fonts.glyph(ch, TextStyle::REGULAR, Presentation::Text));
        let mut reused = Rasterizer::new();
        let _r = reused.render(&fonts, r, at(Antialias::Grayscale)).unwrap();
        assert_eq!(reused.render(&fonts, a, at(Antialias::Grayscale)).unwrap(), direct(&fonts, a));
        let Pixels::Mask(mask) = direct(&fonts, a).pixels else { panic!("a coverage mask") };
        assert!(
            mask.contains(&255)
                && mask.iter().copied().filter(|c| *c == 0).count() > mask.len() / 3
        );
    }

    /// The coordinates of a glyph on the axes of its face do not reach the next face.
    #[test]
    #[cfg_attr(miri, ignore = "fontdb maps the font files; Miri cannot map memory")]
    fn a_face_is_not_drawn_at_the_weight_of_the_one_before() {
        // The embedded font, with an axis that is not asked for: it stays at its default.
        let mut font = crate::font::EMBEDDED.to_vec();
        for at in 0..font.len() - 4 {
            if &font[at..at + 4] == b"wght" {
                font[at..at + 4].copy_from_slice(b"XXXX");
            }
        }
        let (_dir, system) = crate::test_fonts::one_font(&font);
        let family = Family::System(crate::font::EMBEDDED_FAMILY);
        let mut fonts = Fonts::new(family, Some(system)).unwrap();
        let glyph = fonts.glyph('A', TextStyle::REGULAR, Presentation::Text);
        assert!(fonts.face(glyph.face).unwrap().weight_setting(400).is_none());
        let mut embedded = Fonts::new(Family::Embedded, None).unwrap();
        let bold = TextStyle { weight: 800, ..TextStyle::REGULAR };
        let bold = embedded.glyph('A', bold, Presentation::Text);
        let mut reused = Rasterizer::new();
        let _bold = reused.render(&embedded, bold, at(Antialias::Grayscale)).unwrap();
        let after = reused.render(&fonts, glyph, at(Antialias::Grayscale)).unwrap();
        assert_eq!(after, direct(&fonts, glyph));
    }

    #[test]
    #[cfg_attr(miri, ignore = "fontdb maps the font files; Miri cannot map memory")]
    fn only_a_face_of_the_coverage_search_is_not_hinted() {
        let chosen = Family::System("Ferrum Test Greek");
        for (family, is_hinted) in [(chosen, true), (Family::Embedded, false)] {
            let (_dir, system) = crate::test_fonts::fixture_fonts();
            let mut fonts = Fonts::new(family, Some(system)).unwrap();
            let glyph = fonts.glyph('ε', TextStyle::REGULAR, Presentation::Text);
            let at = At { size: 13.0, ..at(Antialias::Grayscale) };
            let request = Request { face: fonts.face(glyph.face).unwrap(), glyph, at };
            let [plain, hinted] = [false, true].map(|hint| {
                let mut raster = Rasterizer::new();
                let draw = |font: FontRef<'_>| raster.scale_into(font, &request, hint);
                assert_eq!(request.face.with_font(fonts.system(), draw), Some(true));
                convert(&raster.image, 0.0).unwrap().pixels
            });
            assert_ne!(plain, hinted, "hinting shows");
            let drawn = Rasterizer::new().render(&fonts, glyph, at).unwrap().pixels;
            assert_eq!(drawn, if is_hinted { hinted } else { plain }, "{family:?}");
        }
    }

    /// A bitmap of Apple's kind that is too large is decoded once, and looks as it did when it was
    /// decoded at the size asked for first.
    #[test]
    #[cfg_attr(miri, ignore = "fontdb maps the font files; Miri cannot map memory")]
    fn a_bitmap_too_large_for_its_cells_is_decoded_once() {
        let (_dir, system) = crate::test_fonts::bitmap_font('λ', 40);
        let mut fonts = Fonts::new(Family::Embedded, Some(system)).unwrap();
        let glyph = fonts.glyph('λ', TextStyle::REGULAR, Presentation::Text);
        let face = fonts.face(glyph.face).unwrap();
        assert!(face.is_color());
        let fit = Fit { width: 14, height: 16 };
        for (size, is_too_large) in [(12.0, false), (17.5, true), (26.0, true), (60.0, true)] {
            let at = At { size, fit, subpixel: 0, antialias: Antialias::Grayscale };
            let request = Request { face, glyph, at };
            let mut twice = Rasterizer::new();
            let mut old = twice.render_at(&fonts, request).unwrap();
            assert_eq!(old.width > fit.width || old.height > fit.height, is_too_large, "{size}");
            if is_too_large {
                let scale = ratio(fit.width, old.width).min(ratio(fit.height, old.height));
                let at = At { size: size * scale, ..at };
                old = twice.render_at(&fonts, Request { at, ..request }).unwrap();
            }
            let mut raster = Rasterizer::new();
            let drawn = raster.render(&fonts, glyph, at).unwrap();
            assert_eq!((drawn.pixels, raster.drawn), (old.pixels, 1), "at {size}");
        }
    }

    #[test]
    fn lcd_text_has_coverage_per_channel() {
        let mut fonts = Fonts::new(Family::Embedded, None).unwrap();
        let glyph = fonts.glyph('W', TextStyle::REGULAR, Presentation::Text);
        let image = Rasterizer::new().render(&fonts, glyph, at(Antialias::Lcd)).unwrap();
        let Pixels::Subpixel(pixels) = image.pixels else { panic!("subpixel coverage") };
        let fringed = pixels.iter().any(|&p| {
            let [_, r, g, b] = p.to_be_bytes();
            r != g || g != b
        });
        assert!(fringed, "the channels differ at the edges");
    }

    #[test]
    fn straight_alpha_is_premultiplied_and_premultiplied_is_kept() {
        assert_eq!(premultiply([255, 128, 0, 128], Alpha::Straight), 0x8080_4000);
        assert_eq!(premultiply([200, 100, 0, 100], Alpha::Premultiplied), 0x6464_6400);
        assert_eq!(premultiply([10, 20, 30, 255], Alpha::Straight), 0xFF0A_141E);
    }
}
