//! Resolution of a cell's protocol style into the painter's plain values (`ferrum-render` takes
//! no terminal type): palette and default colors from the theme, bold-is-bright, dim, inverse,
//! hidden, screen-wide reverse video (DECSCNM), weight, slant, underline and strokes.

use ferrum_proto::{Attrs, Color, ColorKind, Style, Underline as ProtoUnderline};
use ferrum_render::font::{BOLD_WEIGHT, REGULAR_WEIGHT, Slant, TextStyle};
use ferrum_render::{Fade, Rgb, Strokes, Underline};

use crate::theme::{TerminalColors, blend, config, rgb};

/// Bold text in one of the 8 normal colors uses the bright copy, 8 entries later.
const BRIGHT_OFFSET: u8 = 8;

/// Whether bold text in the first 8 colors is drawn in the bright colors (the
/// `appearance.bold_is_bright` setting).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum BoldIsBright {
    /// Bold switches to the bright palette.
    On,
    /// Bold only changes the weight.
    Off,
}

/// Whether the whole screen is in reverse video (DECSCNM).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ScreenVideo {
    /// Normal.
    Normal,
    /// Default foreground and background swapped.
    Reverse,
}

/// A style's resolved look.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Look {
    pub(crate) fg: Rgb,
    pub(crate) bg: Rgb,
    pub(crate) underline_color: Rgb,
    pub(crate) style: TextStyle,
    pub(crate) underline: Underline,
    pub(crate) strokes: Strokes,
}

/// Resolves styles with one theme and the settings that change colors.
#[derive(Debug, Clone, PartialEq)]
pub struct Resolver {
    colors: TerminalColors,
    bold_is_bright: BoldIsBright,
    video: ScreenVideo,
    /// Dim (faint, SGR 2) text: percent of its color over the background
    /// (`appearance.dim_text`).
    dim_percent: u8,
    /// Smallest contrast of text against its background (`appearance.minimum_contrast`).
    min_contrast: f32,
    /// Whether the session has a program: the colors of one that ended are dimmed.
    is_ended: bool,
}

impl Resolver {
    /// A resolver for `colors`, with the default dim intensity.
    pub fn new(colors: TerminalColors, bold_is_bright: BoldIsBright) -> Self {
        let dim_percent = ferrum_config::DimText::default().get();
        let min_contrast = ferrum_config::MinimumContrast::default().get();
        Self {
            colors,
            bold_is_bright,
            video: ScreenVideo::Normal,
            dim_percent,
            min_contrast,
            is_ended: false,
        }
    }

    /// The same with dim text at `percent` of its color (`appearance.dim_text`).
    #[must_use]
    pub fn with_dim(self, percent: u8) -> Self {
        Self { dim_percent: percent, ..self }
    }

    /// The same with text at least `ratio`:1 on its background (`appearance.minimum_contrast`,
    /// `docs/14` Q-43).
    #[must_use]
    pub fn with_min_contrast(self, ratio: f32) -> Self {
        Self { min_contrast: ratio, ..self }
    }

    /// The same with the colors of a session that ended (`docs/09` §12): all as dim as dim text.
    #[must_use]
    pub(crate) fn ended(self) -> Self {
        Self { is_ended: true, ..self }
    }

    /// How pale the colors of a session that ended are; `None` while it has a program.
    pub(crate) fn fade(&self) -> Option<Fade> {
        self.is_ended.then(|| Fade { toward: self.background(), percent: self.dim_percent })
    }

    /// `color` as [`Self::fade`] says.
    pub(crate) fn faded(&self, color: Rgb) -> Rgb {
        self.fade().map_or(color, |fade| blend(color, fade.toward, fade.percent))
    }

    /// The same with `background` as the default one (`appearance.project_tint`).
    #[must_use]
    pub(crate) fn with_background(mut self, background: Rgb) -> Self {
        self.colors.background = background;
        self
    }

    /// The default background (padding, blank cells).
    pub fn background(&self) -> Rgb {
        self.default_colors().1
    }

    /// The default foreground.
    pub fn foreground(&self) -> Rgb {
        self.default_colors().0
    }

    /// The theme colors.
    pub fn colors(&self) -> &TerminalColors {
        &self.colors
    }

    /// Sets the screen's reverse video mode; `true` when it changed.
    pub(crate) fn set_video(&mut self, video: ScreenVideo) -> bool {
        let changed = self.video != video;
        self.video = video;
        changed
    }

    fn default_colors(&self) -> (Rgb, Rgb) {
        match self.video {
            ScreenVideo::Normal => (self.colors.foreground, self.colors.background),
            ScreenVideo::Reverse => (self.colors.background, self.colors.foreground),
        }
    }

    /// The look of `style`.
    pub(crate) fn look(&self, style: &Style<'_>) -> Look {
        let attrs = style.attrs;
        let bold = attrs.contains(Attrs::BOLD);
        let bright = bold && self.bold_is_bright == BoldIsBright::On;
        // The bright default is a lighter foreground: only where the default foreground is the
        // theme's normal one (not under reverse video or SGR 7), so it never lands near the
        // background.
        let normal_default = self.video == ScreenVideo::Normal && !attrs.contains(Attrs::INVERSE);
        let (fg_default, bg_default) = self.default_colors();
        let mut fg = match style.fg.kind() {
            ColorKind::Default if bright && normal_default => self.colors.bright_foreground,
            ColorKind::Indexed(index) if bright && index < BRIGHT_OFFSET => {
                self.palette(index + BRIGHT_OFFSET)
            }
            _ => self.color(style.fg, fg_default),
        };
        let mut bg = self.color(style.bg, bg_default);
        if attrs.contains(Attrs::INVERSE) {
            (fg, bg) = (bg, fg);
        }
        if attrs.contains(Attrs::DIM) {
            fg = blend(fg, bg, self.dim_percent);
        }
        if self.min_contrast > ferrum_config::MinimumContrast::MIN {
            fg = rgb(ferrum_config::readable(config(fg), config(bg), self.min_contrast));
        }
        if attrs.contains(Attrs::HIDDEN) {
            fg = bg;
        }
        let mut underline_color = match style.underline_color.kind() {
            ColorKind::Default => fg,
            _ => self.color(style.underline_color, fg),
        };
        for color in [&mut fg, &mut bg, &mut underline_color] {
            *color = self.faded(*color);
        }
        let mut strokes = Strokes::NONE;
        if attrs.contains(Attrs::STRIKE) {
            strokes = strokes.with(Strokes::STRIKEOUT);
        }
        if attrs.contains(Attrs::OVERLINE) {
            strokes = strokes.with(Strokes::OVERLINE);
        }
        Look {
            fg,
            bg,
            underline_color,
            style: TextStyle {
                weight: if bold { BOLD_WEIGHT } else { REGULAR_WEIGHT },
                slant: if attrs.contains(Attrs::ITALIC) { Slant::Italic } else { Slant::Upright },
            },
            underline: underline(attrs.underline()),
            strokes,
        }
    }

    fn color(&self, color: Color, default: Rgb) -> Rgb {
        match color.kind() {
            ColorKind::Indexed(index) => self.palette(index),
            ColorKind::Rgb(red, green, blue) => Rgb::new(red, green, blue),
            _ => default,
        }
    }

    fn palette(&self, index: u8) -> Rgb {
        self.colors.palette.get(usize::from(index)).copied().unwrap_or(self.colors.foreground)
    }
}

fn underline(underline: ProtoUnderline) -> Underline {
    match underline {
        ProtoUnderline::Single => Underline::Single,
        ProtoUnderline::Double => Underline::Double,
        ProtoUnderline::Curly => Underline::Curly,
        ProtoUnderline::Dotted => Underline::Dotted,
        ProtoUnderline::Dashed => Underline::Dashed,
        _ => Underline::None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Theme;

    fn resolver(bold: BoldIsBright) -> Resolver {
        Resolver::new(Theme::ferrum_dark().unwrap().terminal, bold)
    }

    fn style(attrs: Attrs, fg: Color, bg: Color) -> Style<'static> {
        Style { attrs, fg, bg, underline_color: Color::DEFAULT, link: None }
    }

    #[test]
    fn defaults_palette_and_truecolor() {
        let r = resolver(BoldIsBright::Off);
        let look = r.look(&style(Attrs::NONE, Color::DEFAULT, Color::DEFAULT));
        assert_eq!((look.fg, look.bg), (r.colors.foreground, r.colors.background));
        let look = r.look(&style(Attrs::NONE, Color::indexed(196), Color::rgb(1, 2, 3)));
        assert_eq!((look.fg, look.bg), (Rgb::new(255, 0, 0), Rgb::new(1, 2, 3)));
        assert_eq!(look.underline_color, look.fg);
    }

    #[test]
    fn bold_is_bright_only_when_set() {
        let bold = style(Attrs::BOLD, Color::indexed(1), Color::DEFAULT);
        assert_eq!(
            resolver(BoldIsBright::Off).look(&bold).fg,
            resolver(BoldIsBright::Off).colors.palette[1]
        );
        let on = resolver(BoldIsBright::On);
        assert_eq!(on.look(&bold).fg, on.colors.palette[9]);
        assert_eq!(on.look(&bold).style.weight, BOLD_WEIGHT);
        let bold_default = style(Attrs::BOLD, Color::DEFAULT, Color::DEFAULT);
        assert_eq!(on.look(&bold_default).fg, on.colors.bright_foreground);
        let inverse = style(Attrs::BOLD.with(Attrs::INVERSE), Color::DEFAULT, Color::DEFAULT);
        let look = on.look(&inverse);
        assert_eq!((look.fg, look.bg), (on.colors.background, on.colors.foreground), "SGR 7");
        let mut reverse = resolver(BoldIsBright::On);
        reverse.set_video(ScreenVideo::Reverse);
        let look = reverse.look(&bold_default);
        assert_eq!(look.fg, reverse.colors.background, "DECSCNM: the normal (dark) default");
    }

    #[test]
    fn inverse_hidden_dim_and_reverse_video() {
        let mut r = resolver(BoldIsBright::Off);
        let (fg, bg) = (r.colors.foreground, r.colors.background);
        let inverse = r.look(&style(Attrs::INVERSE, Color::DEFAULT, Color::DEFAULT));
        assert_eq!((inverse.fg, inverse.bg), (bg, fg));
        let hidden = r.look(&style(Attrs::HIDDEN, Color::DEFAULT, Color::DEFAULT));
        assert_eq!(hidden.fg, hidden.bg);
        let dim = r.look(&style(Attrs::DIM, Color::DEFAULT, Color::DEFAULT));
        assert_eq!(dim.fg, blend(fg, bg, 66), "appearance.dim_text default");
        let faint = r.clone().with_dim(10).look(&style(Attrs::DIM, Color::DEFAULT, Color::DEFAULT));
        assert_eq!(faint.fg, blend(fg, bg, 10));
        let plain = style(Attrs::default(), Color::DEFAULT, Color::DEFAULT);
        assert_eq!(r.clone().ended().look(&plain).fg, dim.fg, "of a session that ended");
        assert!(r.set_video(ScreenVideo::Reverse));
        assert_eq!(r.background(), fg);
        let attrs = Attrs::STRIKE
            .with(Attrs::OVERLINE)
            .with(Attrs::ITALIC)
            .with_underline(ProtoUnderline::Curly);
        let look = r.look(&style(attrs, Color::DEFAULT, Color::DEFAULT));
        assert!(look.strokes.contains(Strokes::STRIKEOUT.with(Strokes::OVERLINE)));
        assert_eq!(look.style.slant, Slant::Italic);
        assert_eq!(look.underline, Underline::Curly);
    }

    #[test]
    fn the_minimum_contrast_changes_only_text_below_it() {
        let ratio = |look: Look| ferrum_config::contrast(config(look.fg), config(look.bg));
        let black = style(Attrs::NONE, Color::indexed(0), Color::DEFAULT);
        let off = resolver(BoldIsBright::Off);
        assert!(ratio(off.look(&black)) < 1.2, "docs/14 Q-43: as the program chose it");
        let on = off.clone().with_min_contrast(4.5);
        assert!(ratio(on.look(&black)) >= 4.5);
        let on_cyan = style(Attrs::NONE, Color::indexed(0), Color::indexed(6));
        assert_eq!(on.look(&on_cyan), off.look(&on_cyan), "readable already");
        let hidden = on.look(&style(Attrs::HIDDEN, Color::DEFAULT, Color::DEFAULT));
        assert_eq!(hidden.fg, hidden.bg, "hidden text stays hidden");
    }
}
