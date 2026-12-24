//! What a pane says below the rows of a session with no program (`docs/09` §12): the banner of
//! one that ended (*Restart*, *Close*), or the card of one whose shell did not start (the
//! reason, the command, *Edit profile*, *Retry*).

use ferrum_proto::SessionId;
use ferrum_render::{Rect, Rgb};

use crate::draw::{Canvas, TextSize, UiText};
use crate::geometry::{Point, Scale, inset};
use crate::model::{SessionEntry, SessionState};
use crate::strings::ended as text;
use crate::tokens;
use crate::widgets::form::{self, ButtonLook, Focus, Interaction};
use crate::wrap::wrapped;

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

/// Ends the text there is no room for.
const MORE_TEXT: &str = crate::strings::MORE;

/// Which session's card, and which button of it.
pub type EndedId = (SessionId, EndedButton);

/// The card of one session.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EndedCard {
    session: SessionId,
    /// What it says, a line each; a single one shares the row of the buttons when it fits.
    lines: Vec<String>,
    buttons: [(EndedButton, &'static str, Rect); 2],
    rect: Rect,
    text: CardText,
}

/// Where the text of a card goes: rows of `cols` cells and `row` pixels.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
struct CardText {
    rect: Rect,
    cols: usize,
    row: u32,
    /// How many rows have room, and whether those are all.
    shown: usize,
    is_whole: bool,
}

/// The panel with the whole text of a card whose pane has no room for it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Details {
    /// Where it is.
    pub rect: Rect,
    cols: usize,
    row: u32,
    pad: u32,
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
        Some(Self {
            session: entry.id,
            lines,
            buttons,
            rect: Rect::default(),
            text: CardText::default(),
        })
    }

    /// Its session.
    pub fn session(&self) -> SessionId {
        self.session
    }

    /// Its buttons, in order.
    pub fn buttons(&self) -> impl Iterator<Item = EndedId> + '_ {
        self.buttons.iter().map(|(button, ..)| (self.session, *button))
    }

    /// The height it takes of a pane's `room`, with rows of `size.1` pixels: what its whole text
    /// needs, with its padding when that is at most half of the room.
    pub fn height(&self, room: Rect, size: (Scale, u32), text: &UiText) -> u32 {
        let pad = size.0.px(tokens::SPACING * 2);
        let inner = inset(room, pad, 0);
        let own = if self.is_beside(inner.width, pad, text) {
            0
        } else {
            self.rows(cols(inner.width, text)).count()
        };
        let least = u32::try_from(own).unwrap_or(u32::MAX).saturating_add(1).saturating_mul(size.1);
        let wanted = least.saturating_add(pad.saturating_mul(2));
        wanted.min(least.max(room.height / 2)).min(room.height)
    }

    /// Its text in rows of `cols` cells, each with the number of its line.
    fn rows(&self, cols: usize) -> impl Iterator<Item = (usize, &str)> {
        let lines = self.lines.iter().enumerate();
        lines.flat_map(move |(line, text)| wrapped(text, cols).map(move |row| (line, row)))
    }

    /// Whether its text fits at the left of the buttons, in a card `width` wide inside.
    fn is_beside(&self, width: u32, pad: u32, text: &UiText) -> bool {
        let [line] = self.lines.as_slice() else { return false };
        let buttons = self.buttons.iter().fold(0_u32, |sum, (_, label, _)| {
            sum.saturating_add(button_width(label, pad, text)).saturating_add(pad)
        });
        text.width(line, TextSize::Body).saturating_add(buttons) <= width
    }

    /// Places it at `rect`: the buttons in the last row, at the right, its text above them, or
    /// beside them when it fits there.
    pub fn lay_out(&mut self, rect: Rect, (scale, row): (Scale, u32), text: &UiText) {
        self.rect = rect;
        let pad = scale.px(tokens::SPACING * 2);
        let inner = inset(rect, pad, 0);
        let cols = cols(inner.width, text);
        let own = if self.is_beside(inner.width, pad, text) { 0 } else { self.rows(cols).count() };
        let rows = u32::try_from(own).unwrap_or(u32::MAX).saturating_add(1);
        let spare = rect.height.saturating_sub(rows.saturating_mul(row));
        let inner = inset(inner, 0, pad.min(spare / 2));
        let height = row.min(inner.height);
        let mut right = inner.right();
        for (_, label, place) in self.buttons.iter_mut().rev() {
            let width = button_width(label, pad, text).min(right.saturating_sub(inner.x));
            let x = right.saturating_sub(width);
            *place = Rect { x, y: inner.bottom().saturating_sub(height), width, height };
            right = x.saturating_sub(pad).max(inner.x);
        }
        let above = Rect { height: inner.height.saturating_sub(height), ..inner };
        let room = usize::try_from(above.height / row.max(1)).unwrap_or(usize::MAX);
        self.text = if own == 0 {
            CardText {
                rect: Rect { y: inner.bottom().saturating_sub(height), height, ..inner },
                cols,
                row: height,
                shown: 1,
                is_whole: true,
            }
        } else {
            CardText { rect: above, cols, row, shown: own.min(room), is_whole: own <= room }
        };
    }

    /// Whether its pane has room for all of its text.
    pub fn is_whole(&self) -> bool {
        self.text.is_whole
    }

    /// Where a panel with all of its text goes in the window `area`: above the card, else below
    /// it.
    pub fn details(&self, area: Rect, (scale, row): (Scale, u32), text: &UiText) -> Details {
        let pad = scale.px(tokens::SPACING * 2);
        let widest = self.lines.iter().map(|line| text.width(line, TextSize::Body)).max();
        let room = area.width.saturating_sub(pad.saturating_mul(2));
        let width = widest.unwrap_or_default().min(room);
        let cols = cols(width, text);
        let rows = u32::try_from(self.rows(cols).count()).unwrap_or(u32::MAX);
        let height = rows.saturating_mul(row).saturating_add(pad.saturating_mul(2));
        let above = self.rect.y.checked_sub(height).filter(|y| *y >= area.y);
        let at = Point::new(self.rect.x, above.unwrap_or(self.rect.bottom()));
        let size = (width.saturating_add(pad.saturating_mul(2)), height);
        Details { rect: crate::overlay::anchored(area, size, at), cols, row, pad }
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
        self.paint_text(canvas);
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
    /// Paints the rows of its text there is room for, the last one marked when more follow.
    fn paint_text(&self, canvas: &mut Canvas<'_, '_>) {
        let text = self.text;
        let mut rows = form::Rows::new(text.rect, text.row, 0);
        for (index, (line, part)) in self.rows(text.cols).take(text.shown).enumerate() {
            let mut row = rows.next_row();
            let style = form::body(self.color(canvas, line));
            if !text.is_whole && index + 1 == text.shown {
                let mark = canvas.text.width(MORE_TEXT, TextSize::Body);
                let end = row.right().saturating_sub(mark);
                canvas.text(MORE_TEXT, end, row, style);
                row.width = row.width.saturating_sub(mark);
            }
            canvas.text(part, row.x, row, style);
        }
    }

    /// Paints all of its text in the panel `details`.
    pub fn paint_details(&self, canvas: &mut Canvas<'_, '_>, details: Details) {
        form::panel(canvas, details.rect);
        let inner = inset(details.rect, details.pad, details.pad);
        let mut rows = form::Rows::new(inner, details.row, 0);
        for (line, part) in self.rows(details.cols) {
            let row = rows.next_row();
            canvas.text(part, row.x, row, form::body(self.color(canvas, line)));
        }
    }

    /// The color of its line `line`: a reason in the danger color, over the command.
    fn color(&self, canvas: &Canvas<'_, '_>, line: usize) -> Rgb {
        let chrome = canvas.theme.chrome;
        match (self.lines.len(), line) {
            (1, _) => chrome.text,
            (_, 0) => chrome.danger,
            _ => chrome.muted,
        }
    }
}

/// The cells of the UI font in `width` pixels.
fn cols(width: u32, text: &UiText) -> usize {
    usize::try_from(width / text.width(" ", TextSize::Body).max(1)).unwrap_or(usize::MAX)
}

/// The width of a button with `label`.
fn button_width(label: &str, pad: u32, text: &UiText) -> u32 {
    text.width(label, TextSize::Body).saturating_add(pad.saturating_mul(2))
}
