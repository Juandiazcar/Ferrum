//! WCAG 2 contrast (`docs/09` §9: at least 4.5:1 for text; `docs/14` Q-43).

use std::sync::LazyLock;

use crate::value::Rgb;

/// Steps between the color and black or white when looking for a readable one.
const STEPS: u32 = 64;
/// Halvings that find one of [`STEPS`] steps.
const HALVINGS: u32 = 6;
/// Added to both luminances by WCAG 2 (the light a screen reflects).
const FLARE: f32 = 0.05;
/// The luminance black and white are equally readable on: `sqrt(1.05 * 0.05) - 0.05`.
const MIDDLE: f32 = 0.179;

/// Linear light of each channel value (sRGB).
static LINEAR: LazyLock<[f32; 256]> = LazyLock::new(|| {
    let mut table = [0.0; 256];
    for (value, light) in (0_u8..=u8::MAX).zip(table.iter_mut()) {
        let value = f32::from(value) / f32::from(u8::MAX);
        *light =
            if value <= 0.040_45 { value / 12.92 } else { ((value + 0.055) / 1.055).powf(2.4) };
    }
    table
});

/// WCAG 2 relative luminance: 0 for black, 1 for white.
fn luminance(color: Rgb) -> f32 {
    let light = |value: u8| LINEAR.get(usize::from(value)).copied().unwrap_or_default();
    0.2126 * light(color.r) + 0.7152 * light(color.g) + 0.0722 * light(color.b)
}

fn ratio(a: f32, b: f32) -> f32 {
    (a.max(b) + FLARE) / (a.min(b) + FLARE)
}

/// The contrast ratio of two colors, 1 to 21.
///
/// ```
/// use ferrum_config::{Rgb, contrast};
/// let (black, white) = (Rgb { r: 0, g: 0, b: 0 }, Rgb { r: 255, g: 255, b: 255 });
/// assert!((contrast(black, white) - 21.0).abs() < 0.01);
/// ```
pub fn contrast(a: Rgb, b: Rgb) -> f32 {
    ratio(luminance(a), luminance(b))
}

/// `color` when it has at least the contrast `min` against `on`, else the nearest mix with white
/// (or black, on a light color) that has; white or black itself when none has. Allocates nothing.
#[must_use]
pub fn readable(color: Rgb, on: Rgb, min: f32) -> Rgb {
    let light = luminance(on);
    if ratio(luminance(color), light) >= min {
        return color;
    }
    let end = if light < MIDDLE { u8::MAX } else { u8::MIN };
    let end = Rgb { r: end, g: end, b: end };
    let (mut low, mut high) = (0, STEPS);
    for _ in 0..HALVINGS {
        let middle = u32::midpoint(low, high);
        if ratio(luminance(mix(color, end, middle)), light) >= min {
            high = middle;
        } else {
            low = middle;
        }
    }
    mix(color, end, high)
}

/// `step` of [`STEPS`] of the way from `from` to `to`.
fn mix(from: Rgb, to: Rgb, step: u32) -> Rgb {
    let channel = |from: u8, to: u8| {
        let sum = u32::from(from) * STEPS.saturating_sub(step) + u32::from(to) * step;
        // INVARIANT: a weighted mean of two bytes is a byte.
        u8::try_from(sum / STEPS).unwrap_or(to)
    };
    Rgb { r: channel(from.r, to.r), g: channel(from.g, to.g), b: channel(from.b, to.b) }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn color(text: &str) -> Rgb {
        Rgb::parse(text).unwrap()
    }

    #[test]
    fn ratios_match_the_measured_ones() {
        // docs/14 Q-43 and docs/09 §9.
        let near = |a: &str, b: &str, want: f32| {
            let got = contrast(color(a), color(b));
            assert!((got - want).abs() < 0.01, "{a} on {b}: {got}");
        };
        near("#1f2227", "#101214", 1.18);
        near("#1f2227", "#56c2d6", 7.66);
        near("#ffffff", "#ffffff", 1.0);
    }

    #[test]
    fn a_readable_color_stays_and_others_move_just_enough() {
        let (background, text) = (color("#101214"), color("#d7dae0"));
        assert_eq!(readable(text, background, 4.5), text);
        for (faint, on) in [("#1f2227", "#101214"), ("#e0e0e0", "#f0f0f0"), ("#0000ff", "#000000")]
        {
            let moved = readable(color(faint), color(on), 4.5);
            let ratio = contrast(moved, color(on));
            assert!((4.5..5.3).contains(&ratio), "{faint} on {on} became {moved}: {ratio}");
        }
    }

    #[test]
    fn an_impossible_contrast_gives_the_best_there_is() {
        let gray = color("#777777");
        assert_eq!(readable(gray, gray, 21.0), color("#000000"));
        assert_eq!(readable(gray, color("#202020"), 21.0), color("#ffffff"));
    }
}
