//! Drawing helpers for the chrome: rectangles, text on the UI type scale, rounded shapes from
//! cached tiles (`ferrum-render` `chrome`), and the code-drawn icons of [`crate::icons`].
//!
//! The UI uses the terminal's font family at the sizes of `docs/09` §9; its cell metrics are
//! computed once per scale and font generation ([`UiText`]), and rounded shapes are drawn from
//! a small cache of tiles ([`Tiles`]), so painting a frame creates no tile and allocates
//! nothing once the glyphs are cached.

use ferrum_config::Chrome;
use ferrum_render::chrome::{Border, RoundedRect, Tile};
use ferrum_render::font::{CellMetrics, FontSpec, Slant, TextStyle};
use ferrum_render::{Backdrop, Glyphs, Rect, Rgb, Target, TextRun};

use crate::error::UiError;
use crate::geometry::{Scale, center_y};
use crate::theme::Theme;
use crate::tokens;

/// Steps of the type scale (`docs/09` §9).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum TextSize {
    /// 11 px.
    Caption,
    /// 12 px.
    Small,
    /// 13 px.
    Body,
    /// 15 px.
    Title,
    /// 18 px.
    Heading,
}

impl TextSize {
    const ALL: [Self; 5] = [Self::Caption, Self::Small, Self::Body, Self::Title, Self::Heading];

    const fn logical_px(self) -> u32 {
        match self {
            Self::Caption => tokens::TYPE_CAPTION,
            Self::Small => tokens::TYPE_SMALL,
            Self::Body => tokens::TYPE_BODY,
            Self::Title => tokens::TYPE_TITLE,
            Self::Heading => tokens::TYPE_HEADING,
        }
    }

    const fn index(self) -> usize {
        self as usize
    }
}

/// Cell metrics of the type scale at one scale factor and font generation.
#[derive(Debug, Clone, Default)]
pub struct UiText {
    key: Option<(u32, u64)>,
    metrics: [Option<CellMetrics>; 5],
}

impl UiText {
    /// What the metrics were computed for (changes when they are recomputed).
    pub(crate) fn key(&self) -> Option<(u32, u64)> {
        self.key
    }

    /// Recomputes the metrics when the scale or the fonts changed.
    ///
    /// # Errors
    /// [`UiError::Font`] when the font cannot draw at a size (an absurd scale).
    pub fn update(&mut self, glyphs: &Glyphs, scale: Scale) -> Result<(), UiError> {
        let key = (scale.get().to_bits(), glyphs.generation());
        if self.key == Some(key) {
            return Ok(());
        }
        for size in TextSize::ALL {
            #[allow(clippy::cast_precision_loss, reason = "type sizes are small")]
            let spec = FontSpec {
                size_px: size.logical_px() as f32,
                scale_factor: scale.get(),
                line_height: 1.0,
                letter_spacing_px: 0.0,
            };
            let metrics = glyphs.fonts().cell_metrics(&spec)?;
            if let Some(slot) = self.metrics.get_mut(size.index()) {
                *slot = Some(metrics);
            }
        }
        self.key = Some(key);
        Ok(())
    }

    /// The metrics of `size` (`None` before the first [`UiText::update`]).
    pub fn metrics(&self, size: TextSize) -> Option<CellMetrics> {
        self.metrics.get(size.index()).copied().flatten()
    }

    /// The width of `text` at `size`: one cell per character (the UI font is monospaced).
    pub fn width(&self, text: &str, size: TextSize) -> u32 {
        let chars = u32::try_from(text.chars().count()).unwrap_or(u32::MAX);
        chars.saturating_mul(self.metrics(size).map_or(0, |metrics| metrics.width))
    }
}

/// Most rounded-shape tiles kept: the chrome uses a handful (dots, chips, buttons) per theme
/// and scale; past this the cache is emptied (a theme or scale change made the old ones stale).
const MAX_TILES: usize = 32;

/// The tiles of the rounded shapes, by style.
#[derive(Debug, Default)]
pub struct Tiles {
    tiles: Vec<(TileKey, Tile)>,
}

/// What a rounded-shape tile looks like.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct TileKey {
    radius: u32,
    fill: Rgb,
    border: Option<(Rgb, u32)>,
}

impl Tiles {
    /// Bytes of pixels held.
    pub fn bytes(&self) -> usize {
        self.tiles.iter().map(|(_, tile)| tile.bytes()).sum()
    }

    fn get(&mut self, key: TileKey) -> Option<&Tile> {
        let index = if let Some(index) = self.tiles.iter().position(|(k, _)| *k == key) {
            index
        } else {
            {
                #[allow(clippy::cast_precision_loss, reason = "radii and borders are small")]
                let style = RoundedRect {
                    radius: key.radius as f32,
                    fill: key.fill,
                    border: key.border.map(|(color, width)| Border { color, width: width as f32 }),
                };
                let tile = Tile::rounded_rect(&style).ok()?;
                if self.tiles.len() >= MAX_TILES {
                    self.tiles.clear();
                }
                self.tiles.push((key, tile));
                self.tiles.len() - 1
            }
        };
        self.tiles.get(index).map(|(_, tile)| tile)
    }
}

/// A frame's drawing context for the chrome.
#[derive(Debug)]
pub struct Canvas<'a, 'b> {
    /// The window buffer.
    pub target: &'a mut Target<'b>,
    /// The process's glyphs (one per process, shared by every window).
    pub glyphs: &'a mut Glyphs,
    /// Cached rounded shapes.
    pub tiles: &'a mut Tiles,
    /// The type scale's metrics.
    pub text: &'a UiText,
    /// Physical pixels per logical pixel.
    pub scale: Scale,
    /// Colors.
    pub theme: &'a Theme,
    /// The chrome's sizes and tints (`appearance.chrome`).
    pub metrics: Chrome,
}

/// How text is set.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TextStyleSpec {
    /// Size step.
    pub size: TextSize,
    /// Weight (`docs/09` §9 steps).
    pub weight: u16,
    /// Color.
    pub color: Rgb,
}

impl Canvas<'_, '_> {
    /// A chrome size setting (logical pixels) in physical pixels.
    pub fn metric(&self, logical: u16) -> u32 {
        self.scale.px(u32::from(logical))
    }

    /// Fills `rect`.
    pub fn fill(&mut self, rect: Rect, color: Rgb) {
        self.target.fill(rect, color);
    }

    /// Draws `text` from `x`, vertically centered in `line`, clipped to `line`; returns the
    /// pixels it advanced.
    pub fn text(&mut self, text: &str, x: u32, line: Rect, style: TextStyleSpec) -> u32 {
        let Some(metrics) = self.text.metrics(style.size) else { return 0 };
        let row = center_y(line, metrics.height);
        let run = TextRun {
            text,
            x,
            y: row.y,
            metrics,
            style: TextStyle { weight: style.weight, slant: Slant::Upright },
            color: style.color,
            clip: line,
            backdrop: Backdrop::Opaque,
        };
        self.glyphs.draw_text(self.target, &run).saturating_mul(metrics.width)
    }

    /// Draws a rounded rectangle of logical radius `radius`, with an optional 1 px border.
    pub fn rounded(&mut self, rect: Rect, radius: u32, fill: Rgb, border: Option<Rgb>) {
        let radius = self.scale.px(radius).min(rect.width / 2).min(rect.height / 2);
        let border = border.map(|color| (color, self.scale.line(1)));
        let key = TileKey { radius, fill, border };
        if let Some(tile) = self.tiles.get(key) {
            tile.draw(self.target, rect);
        } else {
            self.target.fill(rect, fill);
        }
    }

    /// Draws the keyboard focus ring just inside `rect` (`docs/09` §10: "focus ring visible for
    /// keyboard navigation") in the accent (`docs/spec/docs/design/brand.md`: rust marks focus),
    /// `appearance.chrome.focus_ring` wide.
    pub fn focus_ring(&mut self, rect: Rect) {
        let line = self.metric(self.metrics.focus_ring.get());
        crate::icons::outline(self.target, rect, line, self.theme.chrome.accent);
        // A line of the background inside it: the ring shows on an accent-filled button too.
        let inner = crate::geometry::inset(rect, line, line);
        crate::icons::outline(self.target, inner, self.scale.line(1), self.theme.chrome.chrome_bg);
    }

    /// A filled circle of logical diameter `diameter` centered in `around`.
    pub fn dot(&mut self, around: Rect, diameter: u32, color: Rgb) {
        let side = self.scale.px(diameter).max(1);
        let rect = Rect::new(
            around.x.saturating_add(around.width.saturating_sub(side) / 2),
            around.y.saturating_add(around.height.saturating_sub(side) / 2),
            side,
            side,
        );
        self.rounded(rect, diameter / 2, color, None);
    }
}
