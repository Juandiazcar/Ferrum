//! Painting the settings, as last laid out.

use ferrum_render::{Rect, Rgb};

use crate::draw::{Canvas, TextSize, TextStyleSpec};
use crate::theme::blend;
use crate::tokens;
use crate::widgets::form::{self, Element, Look, Pointer};

use super::layout::{HELP, PROBLEM};
use super::lines::Face;
use super::{Id, SettingsPanel};
use crate::strings::settings as text;

impl SettingsPanel {
    pub(in crate::overlay) fn paint(&self, canvas: &mut Canvas<'_, '_>) {
        form::panel(canvas, self.rect);
        let chrome = canvas.theme.chrome;
        for element in &self.controls.elements {
            match element {
                Element::Label { rect, text, style } => {
                    let color = match *style {
                        HELP => chrome.muted,
                        PROBLEM => chrome.danger,
                        _ => chrome.text,
                    };
                    canvas.text(text, rect.x, *rect, TextStyleSpec { color, ..*style });
                }
                Element::Control { rect, id } => self.control(canvas, *rect, *id),
            }
        }
        self.controls.paint_ring(canvas, |id| matches!(id, Id::Search | Id::Field(_)));
    }

    fn control(&self, canvas: &mut Canvas<'_, '_>, rect: Rect, id: Id) {
        let Some((_, face)) = self.faces.iter().find(|(known, _)| *known == id) else { return };
        let chrome = canvas.theme.chrome;
        let pad = canvas.scale.px(tokens::SPACING * 2);
        match face {
            Face::Button(label, look) => {
                form::button(canvas, rect, label, self.controls.look(id, *look));
            }
            Face::Field(text) => {
                let editing = self.editing.as_ref().filter(|e| Id::Field(e.place) == id);
                let input = match id {
                    Id::Search => Some(&self.search),
                    _ => editing.map(|editing| &editing.input),
                };
                if let Some(input) = input {
                    form::input(canvas, rect, input, self.controls.focus_of(id));
                } else {
                    canvas.rounded(rect, tokens::RADIUS, chrome.status_bg, Some(chrome.border));
                    let inner = crate::geometry::inset(rect, pad, 0);
                    canvas.text(text, inner.x, inner, form::body(chrome.text));
                }
                if id == Id::Search && self.search.text().is_empty() {
                    let inner = crate::geometry::inset(rect, pad, 0);
                    canvas.text(text::HINT_SEARCH, inner.x, inner, form::body(chrome.muted));
                }
            }
            Face::Item { label, colors, is_chosen } => {
                let look = self.controls.look(id, form::ButtonLook::Plain);
                item_ground(canvas, rect, (*is_chosen, look));
                let inner = crate::geometry::inset(rect, pad, 0);
                let weight = if *is_chosen { tokens::WEIGHT_LABEL } else { tokens::WEIGHT_BODY };
                let style = TextStyleSpec { size: TextSize::Body, weight, color: chrome.text };
                canvas.text(label, inner.x, inner, style);
                if let Some(colors) = colors {
                    preview(canvas, inner, colors);
                }
            }
        }
    }
}

/// The background of a list item: the accent's tint when chosen, the text's under the pointer.
fn item_ground(canvas: &mut Canvas<'_, '_>, rect: Rect, (is_chosen, look): (bool, Look)) {
    let chrome = canvas.theme.chrome;
    let mut ground = chrome.chrome_bg;
    if is_chosen {
        ground = blend(chrome.accent, ground, canvas.metrics.selected_tint.get());
    }
    if look.pointer != Pointer::Away {
        ground = blend(chrome.text, ground, canvas.metrics.row_hover_tint.get());
    }
    if ground != chrome.chrome_bg {
        canvas.rounded(rect, tokens::RADIUS, ground, None);
    }
}

/// A theme's colors at the right end of `rect`: its text on its background, then its hues.
fn preview(canvas: &mut Canvas<'_, '_>, rect: Rect, colors: &[Rgb]) {
    let [background, text, hues @ ..] = colors else { return };
    let side = canvas.scale.px(tokens::SPACING * 3);
    let count = u32::try_from(hues.len()).unwrap_or(0);
    let sample = canvas.text.width(text::SAMPLE, TextSize::Small);
    let pad = canvas.scale.px(tokens::SPACING);
    let width = sample + pad * 3 + side * count;
    if width.saturating_mul(2) > rect.width {
        return; // no room beside the name
    }
    let height = canvas.scale.px(tokens::SPACING * 5).min(rect.height);
    let box_ = Rect {
        x: rect.right().saturating_sub(width),
        width,
        ..crate::geometry::center_y(rect, height)
    };
    canvas.rounded(box_, tokens::RADIUS, *background, Some(canvas.theme.chrome.border));
    let style = TextStyleSpec { color: *text, ..HELP };
    canvas.text(text::SAMPLE, box_.x.saturating_add(pad), box_, style);
    let mut x = box_.x.saturating_add(sample).saturating_add(pad * 2);
    for hue in hues {
        let cell = crate::geometry::center_y(Rect { x, width: side, ..box_ }, side);
        canvas.fill(cell, *hue);
        x = x.saturating_add(side);
    }
}
