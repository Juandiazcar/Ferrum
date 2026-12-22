//! A dialog made of rows, for dialogs whose content changes from step to step: text, a path
//! field with a button at its end, and full-width buttons, over right-aligned buttons. The
//! dialog says its rows each time it is laid out; this lays them out, scrolls, hit-tests, walks
//! them with the keyboard and paints them as every other dialog does (`docs/09` §10).

use ferrum_render::Rect;

use crate::action::Action;
use crate::draw::{Canvas, TextSize, TextStyleSpec, UiText};
use crate::geometry::Point;
use crate::input::{Key, KeyEvent, KeyState, NamedKey};
use crate::text_input::{TextInput, TextOutcome};
use crate::widgets::form::{self, ButtonLook, Cells, Element};

use super::controls::{Controls, KeyUse, Scroll};
use super::sheet::Sheet;
use super::{Ctx, Frame};

/// A button of a page.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct Button<Id> {
    pub(super) id: Id,
    pub(super) label: String,
    pub(super) look: ButtonLook,
}

impl<Id> Button<Id> {
    pub(super) fn new(id: Id, label: &str, look: ButtonLook) -> Self {
        Self { id, label: label.to_owned(), look }
    }
}

/// One row of a page.
#[derive(Debug, Clone, PartialEq)]
pub(super) enum Row<Id> {
    /// Text, wrapped over as many rows as it needs.
    Text(String),
    /// A text field and the button after it.
    Field(Id, Button<Id>),
    /// Buttons sharing the row's width.
    Buttons(Vec<Button<Id>>),
}

/// What an event asks of the dialog.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Ask<Id> {
    /// Nothing.
    None,
    /// Close it.
    Close,
    /// Act on this control.
    Act(Id),
    /// Enter in this text field.
    Submit(Id),
}

/// The laid-out rows and how the pointer and the keyboard are on them.
#[derive(Debug)]
pub(super) struct Page<Id> {
    pub(super) rect: Rect,
    pub(super) controls: Controls<Id>,
    scroll: Scroll,
    buttons: Vec<Button<Id>>,
    fields: Vec<Id>,
}

impl<Id> Default for Page<Id> {
    fn default() -> Self {
        Self {
            rect: Rect::default(),
            controls: Controls::default(),
            scroll: Scroll::default(),
            buttons: Vec::new(),
            fields: Vec::new(),
        }
    }
}

impl<Id: Copy + PartialEq> Page<Id> {
    /// A page whose control `id` has the keyboard.
    pub(super) fn focused(id: Id) -> Self {
        let mut page = Self::default();
        page.controls.ui.focused = Some(id);
        page
    }

    /// Lays out `rows` below `title` and `footer` below them.
    pub(super) fn layout(
        &mut self,
        frame: &Frame<'_>,
        (title, rows): (&str, Vec<Row<Id>>),
        footer: Vec<Button<Id>>,
    ) {
        let width = Sheet::new(frame, 1, 0).body.width;
        let rows: Vec<Row<Id>> =
            rows.into_iter().flat_map(|row| lines(row, frame, width)).collect();
        let sheet = Sheet::new(frame, rows.len(), frame.step(16));
        self.rect = sheet.rect;
        self.buttons.clear();
        self.fields.clear();
        let mut at = sheet.rows();
        let mut body = Vec::new();
        for row in rows {
            self.place(frame, (at.next_row(), sheet.gap), (row, &mut body));
        }
        let focused = self.controls.ui.focused;
        let rect = focused.and_then(|id| body.iter().find(|e| e.id() == Some(id)));
        let rect = rect.map(Element::rect);
        self.scroll.apply(&mut body, (sheet.body, sheet.content), rect);
        let mut elements = vec![sheet.title(title)];
        elements.extend(body);
        elements.extend(self.footer(frame, &sheet, footer));
        self.controls.elements = elements;
    }

    fn place(
        &mut self,
        frame: &Frame<'_>,
        (rect, gap): (Rect, u32),
        (row, body): (Row<Id>, &mut Vec<Element<Id>>),
    ) {
        match row {
            Row::Text(text) => {
                let style = form::body(ferrum_render::Rgb::BLACK);
                body.push(Element::Label { rect, text, style });
            }
            Row::Field(id, button) => {
                let width = frame.button_width(&button.label);
                let mut cells = Cells::new(rect, gap);
                let field = cells.take(rect.width.saturating_sub(width.saturating_add(gap)));
                body.push(Element::Control { rect: field, id });
                body.push(Element::Control { rect: cells.take(width), id: button.id });
                self.fields.push(id);
                self.buttons.push(button);
            }
            Row::Buttons(buttons) => {
                let count = u32::try_from(buttons.len()).unwrap_or(u32::MAX).max(1);
                let gaps = gap.saturating_mul(count.saturating_sub(1));
                let width = rect.width.saturating_sub(gaps) / count;
                let mut cells = Cells::new(rect, gap);
                for button in buttons {
                    body.push(Element::Control { rect: cells.take(width), id: button.id });
                    self.buttons.push(button);
                }
            }
        }
    }

    fn footer(
        &mut self,
        frame: &Frame<'_>,
        sheet: &Sheet,
        buttons: Vec<Button<Id>>,
    ) -> Vec<Element<Id>> {
        let widths: Vec<u32> = buttons.iter().map(|b| frame.button_width(&b.label)).collect();
        let used = widths.iter().fold(0, |sum: u32, w| sum.saturating_add(*w + sheet.gap));
        let mut cells = Cells::new(sheet.footer, sheet.gap);
        let _spacer = cells.take(sheet.footer.width.saturating_sub(used));
        let place = |(button, width): (&Button<Id>, u32)| Element::Control {
            rect: cells.take(width),
            id: button.id,
        };
        let placed = buttons.iter().zip(widths).map(place).collect();
        self.buttons.extend(buttons);
        placed
    }

    fn is_field(&self, id: Id) -> bool {
        self.fields.contains(&id)
    }

    /// The text field with the keyboard.
    pub(super) fn field(&self) -> Option<Id> {
        self.controls.ui.focused.filter(|id| self.is_field(*id))
    }

    /// A left click at `point`.
    pub(super) fn click(&mut self, point: Point) -> Ask<Id> {
        let pressed = self.controls.press(point).filter(|id| !self.is_field(*id));
        pressed.map_or(Ask::None, Ask::Act)
    }

    /// A key; `input` is the text field with the keyboard ([`Self::field`]).
    pub(super) fn key(
        &mut self,
        event: &KeyEvent<'_>,
        input: Option<&mut TextInput>,
        ctx: &mut Ctx<'_>,
    ) -> Ask<Id> {
        let fields = std::mem::take(&mut self.fields);
        let used = self.controls.key(event, |id| fields.contains(&id));
        self.fields = fields;
        match used {
            KeyUse::Close => return Ask::Close,
            KeyUse::Moved => return Ask::None,
            // A held key acts once: the next step's button may be the one that replaces data.
            KeyUse::Activate if event.state == KeyState::Repeated => return Ask::None,
            KeyUse::Activate => return self.controls.ui.focused.map_or(Ask::None, Ask::Act),
            KeyUse::Other => {}
        }
        if event.state != KeyState::Released {
            match event.key {
                Key::Named(NamedKey::PageUp) => self.scroll.page(-1),
                Key::Named(NamedKey::PageDown) => self.scroll.page(1),
                _ => {}
            }
        }
        let Some((id, input)) = self.field().zip(input) else { return Ask::None };
        match input.handle_key(event, ctx.platform) {
            TextOutcome::Submit if event.state == KeyState::Pressed => return Ask::Submit(id),
            TextOutcome::Cancel => return Ask::Close,
            TextOutcome::Copy(text) => ctx.out.push(Action::CopyText(text)),
            TextOutcome::PasteRequested(input) => ctx.out.push(Action::PasteText(input)),
            _ => {}
        }
        Ask::None
    }

    pub(super) fn wheel(&mut self, pixels: i32, point: Point) -> bool {
        self.scroll.wheel(pixels, point)
    }

    /// Paints it; `input` gives the text field of an id.
    pub(super) fn paint<'a>(
        &self,
        canvas: &mut Canvas<'_, '_>,
        input: impl Fn(Id) -> Option<&'a TextInput>,
    ) {
        form::panel(canvas, self.rect);
        let color = canvas.theme.chrome.text;
        for element in &self.controls.elements {
            match element {
                Element::Label { rect, text, style } => {
                    canvas.text(text, rect.x, *rect, TextStyleSpec { color, ..*style });
                }
                Element::Control { rect, id } => {
                    if let Some(input) = input(*id) {
                        form::input(canvas, *rect, input, self.controls.focus_of(*id));
                    } else if let Some(button) = self.buttons.iter().find(|b| b.id == *id) {
                        let look = self.controls.look(*id, button.look);
                        form::button(canvas, *rect, &button.label, look);
                    }
                }
            }
        }
        self.controls.paint_ring(canvas, |id| self.is_field(id));
    }

    /// The text shown, a line per row, for tests.
    #[cfg(test)]
    pub(super) fn shown(&self) -> String {
        let labels = self.controls.elements.iter().filter_map(|element| match element {
            Element::Label { text, .. } => Some(text.as_str()),
            Element::Control { .. } => None,
        });
        labels.collect::<Vec<_>>().join("\n")
    }

    /// The look of button `id`, for tests.
    #[cfg(test)]
    pub(super) fn button(&self, id: Id) -> Option<&Button<Id>> {
        self.buttons.iter().find(|button| button.id == id)
    }
}

/// `row` as rows one line high.
fn lines<Id>(row: Row<Id>, frame: &Frame<'_>, width: u32) -> Vec<Row<Id>> {
    match row {
        Row::Text(text) => wrapped(&text, frame.text, width).into_iter().map(Row::Text).collect(),
        other => vec![other],
    }
}

/// `text` in lines of at most `width` pixels, cut between words (inside one only when it is
/// longer than a line, as a session's name can be).
pub(super) fn wrapped(text: &str, ui: &UiText, width: u32) -> Vec<String> {
    let columns = width.checked_div(ui.width("0", TextSize::Body)).unwrap_or(u32::MAX).max(1);
    let (mut lines, mut line, mut used) = (Vec::new(), String::new(), 0);
    for word in text.split(' ') {
        let length = u32::try_from(word.chars().count()).unwrap_or(u32::MAX);
        if used > 0 && length >= columns.saturating_sub(used) {
            lines.push(std::mem::take(&mut line));
            used = 0;
        } else if used > 0 {
            line.push(' ');
            used += 1;
        }
        for ch in word.chars() {
            if used == columns {
                lines.push(std::mem::take(&mut line));
                used = 0;
            }
            line.push(ch);
            used += 1;
        }
    }
    lines.push(line);
    lines
}
