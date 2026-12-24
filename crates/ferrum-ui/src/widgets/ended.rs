//! What a pane says below the rows of a session with no program (`docs/09` §12): the banner of
//! one that ended (*Restart*, *Close*), or the card of one whose shell did not start (the
//! reason, the command, *Edit profile*, *Retry*).

use ferrum_proto::SessionId;
use ferrum_render::Rect;

use crate::draw::{Canvas, TextSize, UiText};
use crate::geometry::{Point, Scale, inset};
use crate::model::{SessionEntry, SessionState};
use crate::strings::ended as text;
use crate::tokens;
use crate::widgets::form::{self, ButtonLook, Focus, Interaction};

/// A button of the card.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum EndedButton {
    /// *Restart*, or *Retry* where nothing ran.
    Restart,
    /// *Close*.
    Close,
    /// *Edit profile*.
    EditProfile,
}

/// Which session's card, and which button of it.
pub type EndedId = (SessionId, EndedButton);

/// The card of one session.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EndedCard {
    session: SessionId,
    /// What it says, a line each; a single one shares the row of the buttons.
    lines: Vec<String>,
    buttons: [(EndedButton, &'static str, Rect); 2],
    rect: Rect,
}

impl EndedCard {
    /// The card of `entry`; `None` while its program runs.
    pub fn of(entry: &SessionEntry) -> Option<Self> {
        let button = |button, label| (button, label, Rect::default());
        let (lines, buttons) = if let Some(failure) = &entry.details.start_failure {
            let lines = vec![
                text::NOT_STARTED.replace(text::REASON, &failure.reason),
                failure.command.clone(),
            ];
            let edit = button(EndedButton::EditProfile, text::EDIT_PROFILE);
            (lines, [edit, button(EndedButton::Restart, text::RETRY)])
        } else {
            let line = match (entry.state, entry.chips.exit_code) {
                (SessionState::Running | SessionState::Activity | SessionState::Bell, _) => {
                    return None;
                }
                (SessionState::Exited, Some(code)) => {
                    text::EXITED_CODE.replace(text::CODE, &code.to_string())
                }
                (SessionState::Exited, None) => text::EXITED.to_owned(),
                (SessionState::Killed, _) => text::KILLED.to_owned(),
                (SessionState::Failed, _) => text::FAILED.to_owned(),
            };
            let close = button(EndedButton::Close, text::CLOSE);
            (vec![line], [button(EndedButton::Restart, text::RESTART), close])
        };
        Some(Self { session: entry.id, lines, buttons, rect: Rect::default() })
    }

    /// Its session.
    pub fn session(&self) -> SessionId {
        self.session
    }

    /// Its buttons, in order.
    pub fn buttons(&self) -> impl Iterator<Item = EndedId> + '_ {
        self.buttons.iter().map(|(button, ..)| (self.session, *button))
    }

    /// The height it wants, with rows of `row` pixels.
    pub fn height(&self, scale: Scale, row: u32) -> u32 {
        let own_rows = if self.lines.len() > 1 { self.lines.len() } else { 0 };
        let rows = u32::try_from(own_rows).unwrap_or(u32::MAX).saturating_add(1);
        rows.saturating_mul(row).saturating_add(scale.px(tokens::SPACING * 2).saturating_mul(2))
    }

    /// Places it at `rect`: the buttons in the last row, at the right.
    pub fn lay_out(&mut self, rect: Rect, (scale, row): (Scale, u32), text: &UiText) {
        self.rect = rect;
        let pad = scale.px(tokens::SPACING * 2);
        let inner = inset(rect, pad, pad);
        let mut right = inner.right();
        let height = row.min(inner.height);
        for (_, label, place) in self.buttons.iter_mut().rev() {
            let width = text.width(label, TextSize::Body).saturating_add(pad.saturating_mul(2));
            let width = width.min(right.saturating_sub(inner.x));
            let x = right.saturating_sub(width);
            *place = Rect { x, y: inner.bottom().saturating_sub(height), width, height };
            right = x.saturating_sub(pad).max(inner.x);
        }
    }

    /// Whether it has no place: a zoomed pane hides its own.
    pub fn is_hidden(&self) -> bool {
        self.rect.height == 0
    }

    /// Whether `point` is on it.
    pub fn contains(&self, point: Point) -> bool {
        point.is_in(self.rect)
    }

    /// The button at `point`.
    pub fn hit(&self, point: Point) -> Option<EndedId> {
        let button = self.buttons.iter().find(|(_, _, rect)| point.is_in(*rect))?;
        Some((self.session, button.0))
    }

    /// Paints it, its buttons as `state` says, and returns where it is.
    pub fn paint(&self, canvas: &mut Canvas<'_, '_>, state: &Interaction<EndedId>) -> Rect {
        let chrome = canvas.theme.chrome;
        canvas.fill(self.rect, chrome.chrome_bg);
        canvas.fill(Rect { height: canvas.scale.line(1), ..self.rect }, chrome.border);
        let pad = canvas.scale.px(tokens::SPACING * 2);
        let inner = inset(self.rect, pad, pad);
        let [(.., first), (.., last)] = self.buttons;
        if let [line] = self.lines.as_slice() {
            let width = first.x.saturating_sub(pad).saturating_sub(inner.x);
            canvas.text(
                line,
                inner.x,
                Rect { x: inner.x, width, ..first },
                form::body(chrome.text),
            );
        } else {
            let mut rows = form::Rows::new(inner, last.height, 0);
            for (line, color) in self.lines.iter().zip([chrome.danger, chrome.muted]) {
                let row = rows.next_row();
                if row.bottom() <= last.y {
                    canvas.text(line, row.x, row, form::body(color));
                }
            }
        }
        for (button, label, rect) in self.buttons {
            let id = (self.session, button);
            let is_main = button == EndedButton::Restart;
            let base = if is_main { ButtonLook::Primary } else { ButtonLook::Plain };
            form::button(canvas, rect, label, state.look(id, base));
            if state.focus_of(id) == Focus::Focused {
                canvas.focus_ring(rect);
            }
        }
        self.rect
    }
}
