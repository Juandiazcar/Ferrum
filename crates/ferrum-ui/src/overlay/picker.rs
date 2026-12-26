//! The color/icon picker of a project (`docs/09` §2 *Change color/icon*, `docs/02` §7
//! `ColorPicker`): the theme's colors as swatches, a `#rrggbb` field for any other color and a
//! field for the icon glyph. A swatch applies at once; Enter in a field applies it (an icon only
//! when it is one glyph, `ferrum_project::is_icon`); an empty icon removes it. `Tab`/`Shift+Tab`
//! walk the swatches and the fields, the arrow keys move along the swatches, `Enter`/`Space`
//! choose a swatch, `Esc` closes.

use ferrum_project::MAX_ICON_BYTES;
use ferrum_render::{Rect, Rgb};

use crate::action::Action;
use crate::draw::Canvas;
use crate::edit::ProjectEdit;
use crate::geometry::Point;
use crate::input::{Key, KeyEvent, KeyState, NamedKey};
use crate::model::ProjectEntry;
use crate::strings;
use crate::text_input::{Cap, TextInput, TextOutcome};
use crate::widgets::form::{self, Cells, Element, Mark, Rows, Step};

use super::controls::{Controls, KeyUse};
use super::{Ctx, Frame, Reply, SWATCHES};

/// Characters of `#rrggbb`.
pub(super) const HEX_CHARS: usize = 7;
/// The red, green and blue bytes of a pixel (`Rgb::pixel`).
const RGB_MASK: u32 = 0x00FF_FFFF;
/// Rows of the picker: the swatches, the color field and the icon field.
const ROWS: u32 = 3;

/// `color` as `#rrggbb`.
pub(super) fn hex_of(color: Rgb) -> String {
    format!("#{:06x}", color.pixel() & RGB_MASK)
}

/// The color a `#rrggbb` field holds, if it holds one.
pub(super) fn parse_hex(text: &str) -> Option<Rgb> {
    ferrum_config::Rgb::parse(text.trim()).map(|color| Rgb::new(color.r, color.g, color.b))
}

/// An icon field's input: one glyph of at most `MAX_ICON_BYTES` bytes (`ferrum-project`).
pub(super) fn icon_input(icon: &str) -> TextInput {
    TextInput::with_cap(icon, Cap::Bytes(MAX_ICON_BYTES))
}

/// What an icon field holds.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum IconField {
    /// Nothing: no icon.
    Empty,
    /// One glyph.
    Glyph(String),
    /// Text that is not one glyph: refused before anything is sent.
    Invalid,
}

impl IconField {
    /// The icon to set; `None` for no icon (an invalid field is never applied).
    pub(super) fn icon(self) -> Option<String> {
        match self {
            Self::Glyph(icon) => Some(icon),
            Self::Empty | Self::Invalid => None,
        }
    }
}

/// What an icon field holds.
pub(super) fn icon_of(input: &TextInput) -> IconField {
    let icon = input.text().trim();
    if icon.is_empty() {
        IconField::Empty
    } else if ferrum_project::is_icon(icon) {
        IconField::Glyph(icon.to_owned())
    } else {
        IconField::Invalid
    }
}

/// What can be clicked or focused.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Id {
    Swatch(usize),
    Hex,
    Icon,
}

fn is_input(id: Id) -> bool {
    matches!(id, Id::Hex | Id::Icon)
}

/// The picker of one project.
#[derive(Debug)]
pub(crate) struct Picker {
    project: ferrum_proto::ProjectId,
    color: Rgb,
    swatches: [Rgb; SWATCHES],
    hex: TextInput,
    icon: TextInput,
    anchor: Point,
    pub(super) rect: Rect,
    controls: Controls<Id>,
}

impl Picker {
    /// The picker of `project` at `anchor`; the icon field has the keyboard.
    pub(crate) fn new(project: &ProjectEntry, anchor: Point) -> Self {
        let mut controls = Controls::default();
        controls.ui.focused = Some(Id::Icon);
        Self {
            project: project.id,
            color: project.color,
            swatches: [Rgb::BLACK; SWATCHES],
            hex: TextInput::new(&hex_of(project.color), HEX_CHARS),
            icon: icon_input(project.icon.as_deref().unwrap_or_default()),
            anchor,
            rect: Rect::default(),
            controls,
        }
    }

    pub(super) fn focused_input(&mut self) -> Option<&mut TextInput> {
        match self.controls.ui.focused? {
            Id::Hex => Some(&mut self.hex),
            Id::Icon => Some(&mut self.icon),
            Id::Swatch(_) => None,
        }
    }

    pub(super) fn layout(&mut self, frame: &Frame<'_>) {
        self.swatches = frame.swatches;
        let side = frame.row;
        let gap = frame.step(1);
        let count = u32::try_from(SWATCHES).unwrap_or(u32::MAX);
        let width = side.saturating_add(gap).saturating_mul(count).saturating_add(frame.step(4));
        let height = frame.row.saturating_mul(ROWS).saturating_add(frame.step(6));
        self.rect = super::anchored(frame.area, (width, height), self.anchor);
        let mut rows = Rows::new(
            crate::geometry::inset(self.rect, frame.step(2), frame.step(2)),
            frame.row,
            gap,
        );
        let swatches = Cells::new(rows.next_row(), gap).split(SWATCHES, side).enumerate();
        let mut elements: Vec<Element<Id>> =
            swatches.map(|(at, rect)| Element::Control { rect, id: Id::Swatch(at) }).collect();
        for (id, label) in [(Id::Hex, strings::FIELD_COLOR), (Id::Icon, strings::FIELD_ICON)] {
            let mut cells = Cells::new(rows.next_row(), gap);
            let label_rect = cells.take(frame.button_width(strings::FIELD_COLOR));
            let style = form::body(Rgb::BLACK);
            elements.push(Element::Label { rect: label_rect, text: label.to_owned(), style });
            elements.push(Element::Control { rect: cells.rest(), id });
        }
        self.controls.elements = elements;
    }

    pub(super) fn hover(&mut self, point: Point) -> bool {
        self.controls.hover(point)
    }

    pub(super) fn release(&mut self) -> bool {
        self.controls.release()
    }

    pub(super) fn click(&mut self, point: Point, ctx: &mut Ctx<'_>) -> Reply {
        if let Some(Id::Swatch(index)) = self.controls.press(point) {
            self.choose_swatch(index, ctx);
        }
        Reply::Keep
    }

    fn choose_swatch(&mut self, index: usize, ctx: &mut Ctx<'_>) {
        if let Some(&color) = self.swatches.get(index) {
            self.recolor(color, ctx);
        }
    }

    fn recolor(&mut self, color: Rgb, ctx: &mut Ctx<'_>) {
        self.color = color;
        self.hex = TextInput::new(&hex_of(color), HEX_CHARS);
        ctx.out.push(Action::EditProject(self.project, ProjectEdit::Recolor(color)));
    }

    pub(super) fn key(&mut self, event: &KeyEvent<'_>, ctx: &mut Ctx<'_>) -> Reply {
        if event.state != KeyState::Released {
            let step = match event.key {
                Key::Named(NamedKey::Right) => Some(Step::Forward),
                Key::Named(NamedKey::Left) => Some(Step::Backward),
                _ => None,
            };
            let on_swatch = |id| matches!(id, Id::Swatch(_));
            if let Some(step) = step
                && self.controls.step_among(step, on_swatch)
            {
                return Reply::Keep;
            }
        }
        match self.controls.key(event, is_input) {
            KeyUse::Close => return Reply::Close,
            KeyUse::Activate => {
                if let Some(Id::Swatch(index)) = self.controls.ui.focused {
                    self.choose_swatch(index, ctx);
                }
                return Reply::Keep;
            }
            KeyUse::Moved => return Reply::Keep,
            KeyUse::Other => {}
        }
        let platform = ctx.platform;
        let Some(input) = self.focused_input() else { return Reply::Keep };
        match input.handle_key(event, platform) {
            TextOutcome::Cancel => return Reply::Close,
            TextOutcome::Submit => self.apply(ctx),
            TextOutcome::PasteRequested(input) => ctx.out.push(Action::PasteText(input)),
            TextOutcome::Copy(text) => ctx.out.push(Action::CopyText(text)),
            _ => {}
        }
        Reply::Keep
    }

    fn apply(&mut self, ctx: &mut Ctx<'_>) {
        match self.controls.ui.focused {
            Some(Id::Hex) => {
                if let Some(color) = parse_hex(self.hex.text()) {
                    self.recolor(color, ctx);
                }
            }
            Some(Id::Icon) => match icon_of(&self.icon) {
                IconField::Invalid => {}
                field => {
                    let edit = ProjectEdit::SetIcon(field.icon());
                    ctx.out.push(Action::EditProject(self.project, edit));
                }
            },
            _ => {}
        }
    }

    pub(super) fn paint(&self, canvas: &mut Canvas<'_, '_>) {
        form::panel(canvas, self.rect);
        let muted = canvas.theme.chrome.muted;
        for element in &self.controls.elements {
            match element {
                Element::Label { rect, text, .. } => {
                    canvas.text(text, rect.x, *rect, form::body(muted));
                }
                Element::Control { rect, id: id @ Id::Swatch(index) } => {
                    let color = self.swatches.get(*index).copied().unwrap_or(Rgb::BLACK);
                    form::swatch(canvas, *rect, color, self.mark(*id, color));
                }
                Element::Control { rect, id } => {
                    let input = if *id == Id::Hex { &self.hex } else { &self.icon };
                    form::input(canvas, *rect, input, self.controls.focus_of(*id));
                }
            }
        }
        self.controls.paint_ring(canvas, is_input);
    }

    fn mark(&self, id: Id, color: Rgb) -> Mark {
        let ui = &self.controls.ui;
        if color == self.color {
            Mark::Chosen
        } else if ui.pressed == Some(id) || ui.hovered == Some(id) {
            Mark::Hovered
        } else {
            Mark::Plain
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::input::Modifiers;
    use crate::layout::Platform;
    use ferrum_proto::{ProjectId, Uuid};

    fn picker() -> Picker {
        let project = ProjectEntry {
            id: ProjectId(Uuid::from_u128(3)),
            name: "p".into(),
            color: Rgb::BLACK,
            icon: None,
            roots: Vec::new(),
            sessions: Vec::new(),
        };
        let mut picker = Picker::new(&project, Point::new(0, 0));
        picker.swatches = [Rgb::new(1, 2, 3); SWATCHES];
        picker.controls.elements = (0..SWATCHES)
            .map(Id::Swatch)
            .chain([Id::Hex, Id::Icon])
            .map(|id| Element::Control { rect: Rect::default(), id })
            .collect();
        picker
    }

    fn key(picker: &mut Picker, key: Key, modifiers: Modifiers, out: &mut Vec<Action>) {
        let _reply = picker
            .key(&KeyEvent::press(key, modifiers), &mut Ctx { platform: Platform::Other, out });
    }

    #[test]
    fn every_swatch_and_field_is_reachable_by_keyboard() {
        let mut out = Vec::new();
        let mut picker = picker();
        key(&mut picker, Key::Named(NamedKey::Tab), Modifiers::NONE, &mut out);
        assert_eq!(picker.controls.ui.focused, Some(Id::Swatch(0)), "from the icon, wrapping");
        key(&mut picker, Key::Named(NamedKey::Right), Modifiers::NONE, &mut out);
        assert_eq!(picker.controls.ui.focused, Some(Id::Swatch(1)), "arrows move along swatches");
        key(&mut picker, Key::Named(NamedKey::Enter), Modifiers::NONE, &mut out);
        let id = ProjectId(Uuid::from_u128(3));
        assert_eq!(out, [Action::EditProject(id, ProjectEdit::Recolor(Rgb::new(1, 2, 3)))]);
        key(&mut picker, Key::Named(NamedKey::Tab), Modifiers::SHIFT, &mut out);
        assert_eq!(picker.controls.ui.focused, Some(Id::Swatch(0)), "Shift+Tab goes back");
    }

    #[test]
    fn only_one_glyph_is_an_icon() {
        let mut out = Vec::new();
        let mut picker = picker();
        picker.icon.paste("ab");
        key(&mut picker, Key::Named(NamedKey::Enter), Modifiers::NONE, &mut out);
        assert!(out.is_empty(), "two glyphs are refused before anything is sent");
        picker.icon = icon_input("λ");
        key(&mut picker, Key::Named(NamedKey::Enter), Modifiers::NONE, &mut out);
        let id = ProjectId(Uuid::from_u128(3));
        assert_eq!(out, [Action::EditProject(id, ProjectEdit::SetIcon(Some("λ".into())))]);
    }
}
