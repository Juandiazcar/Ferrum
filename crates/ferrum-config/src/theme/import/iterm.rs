//! iTerm2: an Apple property list in XML, one dictionary per color with its components as
//! numbers from 0 to 1.
//!
//! A scan over the tags is enough: only `key` and number elements matter, and what sits at the
//! second level belongs to the color named at the first.

use super::{Named, ThemeImportError};
use crate::value::Rgb;

/// Most tags read. Reason: a color preset has about 500 (30 colors of 16 tags).
const MAX_TAGS: usize = 16_384;

/// One color being read.
#[derive(Debug, Default)]
struct Color {
    red: Option<f32>,
    green: Option<f32>,
    blue: Option<f32>,
    is_p3: bool,
}

pub(super) fn parse(text: &str) -> Result<Named, ThemeImportError> {
    let mut out = Named::default();
    let (mut depth, mut name, mut component) = (0_u32, "", "");
    let mut color = Color::default();
    let start = text.find("<plist").ok_or(ThemeImportError::Syntax)?;
    let tags = text.get(start..).unwrap_or_default().split('<').skip(1);
    for (count, tag) in tags.enumerate() {
        let (tag, content) = tag.split_once('>').ok_or(ThemeImportError::Syntax)?;
        if count > MAX_TAGS {
            return Err(ThemeImportError::Syntax);
        }
        let content = content.trim();
        match (tag, depth) {
            ("dict", _) => {
                depth = depth.saturating_add(1);
                color = Color::default();
            }
            ("/dict", _) => {
                if depth == 2 {
                    store(&mut out, name, &color);
                }
                depth = depth.saturating_sub(1);
            }
            ("key", 1) => name = content,
            ("key", 2) => component = content,
            ("real" | "integer" | "string", 2) => color.take(component, content),
            _ => {}
        }
    }
    Ok(out)
}

impl Color {
    fn take(&mut self, component: &str, value: &str) {
        let number = value.parse::<f32>().ok().filter(|number| number.is_finite());
        match component {
            "Red Component" => self.red = number,
            "Green Component" => self.green = number,
            "Blue Component" => self.blue = number,
            "Color Space" => self.is_p3 = value == "P3",
            _ => {}
        }
    }

    /// The color in sRGB. The older `Calibrated` space is read as sRGB: they differ by less than
    /// two themes of the same name do.
    fn rgb(&self) -> Option<Rgb> {
        let (red, green, blue) = (self.red?, self.green?, self.blue?);
        if !self.is_p3 {
            return Some(Rgb { r: byte(red), g: byte(green), b: byte(blue) });
        }
        // Display P3 to sRGB, both with the D65 white point, in linear light.
        let (red, green, blue) = (linear(red), linear(green), linear(blue));
        let r = 1.224_94 * red - 0.224_94 * green;
        let g = -0.042_06 * red + 1.042_06 * green;
        let b = -0.019_64 * red - 0.078_64 * green + 1.098_27 * blue;
        Some(Rgb { r: byte(encoded(r)), g: byte(encoded(g)), b: byte(encoded(b)) })
    }
}

fn store(out: &mut Named, name: &str, color: &Color) {
    let found = &mut out.found;
    let slot = match name {
        "Foreground Color" => &mut found.foreground,
        "Background Color" => &mut found.background,
        "Cursor Color" => &mut found.cursor,
        "Cursor Text Color" => &mut found.cursor_text,
        "Selection Color" => &mut found.selection_bg,
        "Selected Text Color" => &mut found.selection_fg,
        _ => {
            let index = name.strip_prefix("Ansi ").and_then(|rest| rest.strip_suffix(" Color"));
            let index = index.and_then(|index| index.parse::<usize>().ok());
            let Some(slot) = index.and_then(|index| found.ansi.get_mut(index)) else { return };
            slot
        }
    };
    *slot = color.rgb();
}

fn linear(value: f32) -> f32 {
    let value = value.clamp(0.0, 1.0);
    if value <= 0.040_45 { value / 12.92 } else { ((value + 0.055) / 1.055).powf(2.4) }
}

fn encoded(light: f32) -> f32 {
    let light = light.clamp(0.0, 1.0);
    if light <= 0.003_130_8 { light * 12.92 } else { 1.055 * light.powf(1.0 / 2.4) - 0.055 }
}

#[allow(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "clamped to 0..=1 and rounded, so it is a byte"
)]
fn byte(value: f32) -> u8 {
    (value.clamp(0.0, 1.0) * f32::from(u8::MAX)).round() as u8
}
