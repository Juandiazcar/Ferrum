//! Settings → Appearance (`docs/09` §8, `docs/09` §9).
//!
//! Every default and bound below is either fixed by the spec (cited) or chosen and recorded in
//! `docs/14` Q-30 with the reason given here; all of them are editable in the settings UI.

use serde::{Deserialize, Serialize};

use super::chrome::Chrome;
use crate::fields::read_fields;
use crate::value::{Rgb, bounded};

/// Name of the default theme (`docs/09` §9).
pub const DEFAULT_THEME: &str = "Ferrum Dark";

/// Default font family: the embedded variable font (`docs/09` §9, `docs/07` §5).
pub const DEFAULT_FONT_FAMILY: &str = "JetBrains Mono";

bounded!(
    /// Terminal font size in points. Default 13: the 13 px step of the `docs/09` §9 type scale at
    /// UI scale 100 %. Bounds: below 6 pt glyphs are not legible at scale 1.0; above 72 pt a
    /// 1440×900 reference window holds fewer than the 3 rows of the minimum pane (`docs/09` §4).
    FontSize(f32),
    min = 6.0,
    max = 72.0,
    default = 13.0
);
bounded!(
    /// Line height as a multiple of the font's natural height. Default 1.0: the font's own
    /// metrics, no extra rows lost. Bounds: below 0.8 ascenders and descenders of adjacent rows
    /// overlap; above 2.0 half of every row is empty.
    LineHeight(f32),
    min = 0.8,
    max = 2.0,
    default = 1.0
);
bounded!(
    /// Extra space between cells in logical pixels. Default 0: the font's own advance. Bounds:
    /// −2 px keeps cells of a 6 pt font from overlapping; 10 px is wider than a whole cell of the
    /// default size, past any useful spacing.
    LetterSpacing(f32),
    min = -2.0,
    max = 10.0,
    default = 0.0
);
bounded!(
    /// Horizontal window padding in logical pixels (`docs/09` §5: default 8 px). Bound: 64 px,
    /// 16 steps of the 4 px spacing scale (`docs/09` §9); more only hides terminal columns.
    PaddingX(u16),
    min = 0,
    max = 64,
    default = 8
);
bounded!(
    /// Vertical window padding in logical pixels (`docs/09` §5: default 6 px). Bound: as
    /// [`PaddingX`].
    PaddingY(u16),
    min = 0,
    max = 64,
    default = 6
);
bounded!(
    /// Sidebar width in logical pixels (`docs/09` §1: default 248, resizable 160–420).
    SidebarWidth(u16),
    min = 160,
    max = 420,
    default = 248
);
bounded!(
    /// UI scale in percent (`docs/09` §11: 75–200 %; default 100 %, the 1× reference).
    UiScale(u16),
    min = 75,
    max = 200,
    default = 100
);

bounded!(
    /// How long the cursor stays on, then off, while it blinks, in milliseconds (`FR-TERM-017`:
    /// blink configurable). Default 600: xterm's `cursorOnTime`. Bounds: 100 ms is a flicker,
    /// 2 000 ms is barely a blink.
    CursorBlinkMs(u16),
    min = 100,
    max = 2_000,
    default = 600
);
bounded!(
    /// Intensity of dim (faint, SGR 2) text: percent of the way from the background to its color.
    /// Default 66: the faint intensity of xterm and Alacritty (`DIM_FACTOR` 0.66). Bounds: 10 % is
    /// still readable on a dark theme; 90 % is barely dimmer than normal text.
    DimText(u8),
    min = 10,
    max = 90,
    default = 66
);

bounded!(
    /// Smallest contrast ratio (WCAG 2) of terminal text against its background; text below it is
    /// lightened or darkened when painted (`docs/14` Q-43). Default 1: off, so programs show the
    /// exact colors they chose. Bounds: 1 is no contrast at all, 21 is black on white, the two
    /// ends of the WCAG scale.
    MinimumContrast(f32),
    min = 1.0,
    max = 21.0,
    default = 1.0
);

/// Cursor shape (`FR-TERM-017`). Default block: the xterm default shape that `DECSCUSR 0`
/// restores.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[non_exhaustive]
pub enum CursorStyle {
    /// Full cell.
    #[default]
    Block,
    /// Line under the cell.
    Underline,
    /// Vertical bar before the cell.
    Bar,
}

/// Sidebar row density. Default comfortable: the spacing of the `docs/09` §1 mockup.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[non_exhaustive]
pub enum Density {
    /// Default spacing.
    #[default]
    Comfortable,
    /// Tighter rows.
    Compact,
}

/// Appearance section.
#[allow(
    clippy::struct_excessive_bools,
    reason = "each bool is an independent on/off setting shown as a toggle in the UI (docs/09 §8)"
)]
#[derive(Debug, Clone, PartialEq, Serialize)]
#[non_exhaustive]
pub struct Appearance {
    /// Theme name (built-in or user theme file).
    pub theme: String,
    /// Font family name.
    pub font_family: String,
    /// Font size.
    pub font_size: FontSize,
    /// Line height.
    pub line_height: LineHeight,
    /// Letter spacing.
    pub letter_spacing: LetterSpacing,
    /// Draw bold text in the bright palette colors. Default off: bold stays bold in its own color,
    /// so truecolor and 256-color programs render as written.
    pub bold_is_bright: bool,
    /// Font families with ligatures on (`FR-TERM-019`: a toggle per font, off by default, so the
    /// default list is empty).
    pub ligature_fonts: Vec<String>,
    /// Cursor shape.
    pub cursor_style: CursorStyle,
    /// Blink the cursor while the window is focused (`FR-TERM-017`). Default on: the conventional
    /// terminal default; it costs nothing when unfocused or idle (`NFR-PERF-06`).
    pub cursor_blink: bool,
    /// Blink period half (on time, then off time).
    pub cursor_blink_ms: CursorBlinkMs,
    /// Dim text intensity.
    pub dim_text: DimText,
    /// Smallest contrast of terminal text.
    pub minimum_contrast: MinimumContrast,
    /// Sizes and tints of the window chrome.
    pub chrome: Chrome,
    /// Cursor color; `None` uses the theme's cursor color (themes own colors, `docs/09` §9).
    pub cursor_color: Option<Rgb>,
    /// Horizontal padding.
    pub padding_x: PaddingX,
    /// Vertical padding.
    pub padding_y: PaddingY,
    /// Sidebar width.
    pub sidebar_width: SidebarWidth,
    /// Sidebar density.
    pub sidebar_density: Density,
    /// UI scale.
    pub ui_scale: UiScale,
    /// Tint the pane background with the project color (`docs/09` §5: default off).
    pub project_tint: bool,
    /// UI transitions (`docs/09` §10: optional, at most 120 ms). Default on: they are short and
    /// never continuous; reduced motion turns them off.
    pub animations: bool,
    /// Reduced motion (`docs/09` §11). Default off: the user opts in.
    pub reduced_motion: bool,
    /// LCD (subpixel) antialiasing of text on opaque backgrounds (`docs/02` §6: optional, off by
    /// default; grayscale antialiasing is the default).
    pub lcd_text: bool,
}

read_fields!(Appearance {
    theme,
    font_family,
    font_size,
    line_height,
    letter_spacing,
    bold_is_bright,
    ligature_fonts,
    cursor_style,
    cursor_blink,
    cursor_blink_ms,
    dim_text,
    minimum_contrast,
    chrome,
    cursor_color,
    padding_x,
    padding_y,
    sidebar_width,
    sidebar_density,
    ui_scale,
    project_tint,
    animations,
    reduced_motion,
    lcd_text
});

impl Default for Appearance {
    fn default() -> Self {
        Self {
            theme: DEFAULT_THEME.to_owned(),
            font_family: DEFAULT_FONT_FAMILY.to_owned(),
            font_size: FontSize::default(),
            line_height: LineHeight::default(),
            letter_spacing: LetterSpacing::default(),
            bold_is_bright: false,
            ligature_fonts: Vec::new(),
            cursor_style: CursorStyle::default(),
            cursor_blink: true,
            cursor_blink_ms: CursorBlinkMs::default(),
            dim_text: DimText::default(),
            minimum_contrast: MinimumContrast::default(),
            chrome: Chrome::default(),
            cursor_color: None,
            padding_x: PaddingX::default(),
            padding_y: PaddingY::default(),
            sidebar_width: SidebarWidth::default(),
            sidebar_density: Density::default(),
            ui_scale: UiScale::default(),
            project_tint: false,
            animations: true,
            reduced_motion: false,
            lcd_text: false,
        }
    }
}
