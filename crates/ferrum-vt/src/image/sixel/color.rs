//! The color registers of a sixel image (manual, *Color introducer*).

use crate::image::Pixel;
use crate::limits::SIXEL_COLORS;

/// Degrees of a full turn of the hue.
const FULL_TURN: u32 = 360;
/// The manual's hue 0 is blue; the usual one is red, 240 degrees before it.
const BLUE_HUE: u32 = 240;
/// Degrees between two corners of the color hexagon.
const SEXTANT: u32 = 60;
/// Lightness, saturation and the RGB parts are percentages.
const PERCENT: u32 = 100;

/// The VT340's sixteen default colors, RGB in percent (chapter 2 of the manual, *VT340 default
/// color map*).
const VT340_COLORS: [[u32; 3]; 16] = [
    [0, 0, 0],
    [20, 20, 80],
    [80, 13, 13],
    [20, 80, 20],
    [80, 20, 80],
    [20, 80, 80],
    [80, 80, 20],
    [53, 53, 53],
    [26, 26, 26],
    [33, 33, 60],
    [60, 26, 26],
    [33, 60, 33],
    [60, 33, 60],
    [33, 60, 60],
    [60, 60, 33],
    [80, 80, 80],
];

/// A color as `# Pc ; Pu ; Px ; Py ; Pz` writes it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Definition {
    /// Hue in degrees (0 is blue), lightness and saturation in percent.
    Hls([u32; 3]),
    /// Red, green and blue in percent.
    Rgb([u32; 3]),
}

impl Definition {
    /// The color system is Pu; `None` for one the manual does not have.
    pub(super) fn new(system: u32, values: [u32; 3]) -> Option<Self> {
        match system {
            1 => Some(Self::Hls(values)),
            2 => Some(Self::Rgb(values)),
            _ => None,
        }
    }

    fn pixel(self) -> Pixel {
        match self {
            Self::Rgb(parts) => from_percent(parts),
            Self::Hls([hue, lightness, saturation]) => from_hls(hue, lightness, saturation),
        }
    }
}

fn from_percent(parts: [u32; 3]) -> Pixel {
    let [red, green, blue] = parts.map(|part| {
        let value = (part.min(PERCENT) * u32::from(u8::MAX) + PERCENT / 2) / PERCENT;
        u8::try_from(value).unwrap_or(u8::MAX)
    });
    [red, green, blue, u8::MAX]
}

/// The usual conversion of HSL to RGB, in percent, after turning the hue.
fn from_hls(hue: u32, lightness: u32, saturation: u32) -> Pixel {
    let hue = (hue % FULL_TURN + BLUE_HUE) % FULL_TURN;
    let (lightness, saturation) = (lightness.min(PERCENT), saturation.min(PERCENT));
    let chroma = (PERCENT - (2 * lightness).abs_diff(PERCENT)) * saturation / PERCENT;
    let ramp = chroma * (SEXTANT - (hue % (2 * SEXTANT)).abs_diff(SEXTANT)) / SEXTANT;
    let low = lightness - (chroma / 2).min(lightness);
    let parts = match hue / SEXTANT {
        0 => [chroma, ramp, 0],
        1 => [ramp, chroma, 0],
        2 => [0, chroma, ramp],
        3 => [0, ramp, chroma],
        4 => [ramp, 0, chroma],
        _ => [chroma, 0, ramp],
    };
    from_percent(parts.map(|part| part + low))
}

/// The registers.
pub(super) struct Palette(Box<[Pixel; SIXEL_COLORS]>);

impl Default for Palette {
    fn default() -> Self {
        let mut colors = Box::new([from_percent([0; 3]); SIXEL_COLORS]);
        for (color, parts) in colors.iter_mut().zip(VT340_COLORS) {
            *color = from_percent(parts);
        }
        Self(colors)
    }
}

impl Palette {
    pub(super) fn get(&self, register: usize) -> Pixel {
        self.0.get(register).copied().unwrap_or_default()
    }

    pub(super) fn define(&mut self, register: usize, color: Definition) {
        if let Some(slot) = self.0.get_mut(register) {
            *slot = color.pixel();
        }
    }
}
