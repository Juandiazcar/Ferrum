//! The question when the window closes with sessions running (`docs/09` §8 *Window*: "keep daemon
//! sessions: ask/always/never"): *Cancel*, *End sessions* and *Keep running*, which has the
//! keyboard when it opens, for it loses nothing.

use ferrum_render::Rect;

use crate::action::{Action, Leaving};
use crate::draw::{Canvas, TextSize, TextStyleSpec};
use crate::geometry::Point;
use crate::input::{KeyEvent, KeyState};
use crate::strings::{self, close as text};
use crate::tokens;
use crate::widgets::form::{self, ButtonLook, Cells, Element};

use super::controls::{Controls, KeyUse};
use super::page::wrapped;
use super::sheet::Sheet;
use super::{Ctx, Frame, Reply};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Id {
    Cancel,
    End,
    Keep,
}

impl Id {
    /// Its label and its look.
    fn button(self) -> (&'static str, ButtonLook) {
        match self {
            Self::Cancel => (strings::CANCEL, ButtonLook::Plain),
            Self::End => (text::END, ButtonLook::Plain),
            Self::Keep => (text::KEEP, ButtonLook::Primary),
        }
    }
}

/// The question.
#[derive(Debug)]
pub(crate) struct CloseWindow {
    body: String,
    pub(super) rect: Rect,
    controls: Controls<Id>,
}

impl CloseWindow {
    /// Asks about `running` sessions; `None` while there is no connection to count them.
    pub(crate) fn new(running: Option<usize>) -> Self {
        let mut body = String::new();
        match running {
            None => text::NOT_CONNECTED.clone_into(&mut body),
            Some(1) => text::ONE_RUNS.clone_into(&mut body),
            Some(running) => strings::fill(text::SEVERAL_RUN, running, &mut body),
        }
        let mut controls = Controls::default();
        controls.ui.focused = Some(Id::Keep);
        Self { body, rect: Rect::default(), controls }
    }

    pub(super) fn layout(&mut self, frame: &Frame<'_>) {
        let lines = wrapped(&self.body, frame.text, Sheet::new(frame, 1, 0).body.width);
        let sheet = Sheet::new(frame, lines.len(), frame.step(16));
        self.rect = sheet.rect;
        let style = TextStyleSpec {
            size: TextSize::Body,
            weight: tokens::WEIGHT_BODY,
            color: ferrum_render::Rgb::BLACK,
        };
        let mut rows = sheet.rows();
        let mut elements = vec![sheet.title(text::TITLE)];
        elements.extend(lines.into_iter().map(|text| Element::Label {
            rect: rows.next_row(),
            text,
            style,
        }));
        let buttons =
            [Id::Cancel, Id::End, Id::Keep].map(|id| (id, frame.button_width(id.button().0)));
        let used = buttons
            .iter()
            .fold(0_u32, |sum, (_, width)| sum.saturating_add(*width).saturating_add(sheet.gap));
        let mut cells = Cells::new(sheet.footer, sheet.gap);
        let _spacer = cells.take(sheet.footer.width.saturating_sub(used));
        elements
            .extend(buttons.map(|(id, width)| Element::Control { rect: cells.take(width), id }));
        self.controls.elements = elements;
    }

    pub(super) fn hover(&mut self, point: Point) -> bool {
        self.controls.hover(point)
    }

    pub(super) fn release(&mut self) -> bool {
        self.controls.release()
    }

    pub(super) fn click(&mut self, point: Point, ctx: &mut Ctx<'_>) -> Reply {
        self.controls.press(point).map_or(Reply::Keep, |id| activate(id, ctx))
    }

    pub(super) fn key(&mut self, event: &KeyEvent<'_>, ctx: &mut Ctx<'_>) -> Reply {
        if event.state == KeyState::Repeated {
            return Reply::Keep; // the key that asked to close may still be held
        }
        match (self.controls.key(event, |_| false), self.controls.ui.focused) {
            (KeyUse::Close, _) => Reply::Close,
            (KeyUse::Activate, Some(id)) => activate(id, ctx),
            _ => Reply::Keep,
        }
    }

    pub(super) fn paint(&self, canvas: &mut Canvas<'_, '_>) {
        form::panel(canvas, self.rect);
        let color = canvas.theme.chrome.text;
        for element in &self.controls.elements {
            match element {
                Element::Label { rect, text, style } => {
                    canvas.text(text, rect.x, *rect, TextStyleSpec { color, ..*style });
                }
                Element::Control { rect, id } => {
                    let (label, look) = id.button();
                    form::button(canvas, *rect, label, self.controls.look(*id, look));
                }
            }
        }
        self.controls.paint_ring(canvas, |_| false);
    }
}

fn activate(id: Id, ctx: &mut Ctx<'_>) -> Reply {
    match id {
        Id::Cancel => {}
        Id::End => ctx.out.push(Action::Leave(Leaving::EndSessions)),
        Id::Keep => ctx.out.push(Action::Leave(Leaving::KeepSessions)),
    }
    Reply::Close
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::input::{Key, Modifiers, NamedKey};
    use crate::layout::Platform;
    use crate::overlay::tests::frame;

    const TAB: NamedKey = NamedKey::Tab;

    /// What the keys do, one after the other.
    fn after(keys: &[NamedKey]) -> Vec<Action> {
        let mut dialog = CloseWindow::new(Some(2));
        dialog.layout(&frame(800));
        let mut out = Vec::new();
        for key in keys {
            let event = KeyEvent::press(Key::Named(*key), Modifiers::NONE);
            let reply = dialog.key(&event, &mut Ctx { platform: Platform::Other, out: &mut out });
            assert_eq!(matches!(reply, Reply::Close), *key != TAB);
        }
        out
    }

    #[test]
    fn enter_keeps_the_sessions_and_each_button_is_reached_by_tab() {
        let enter = NamedKey::Enter;
        assert_eq!(after(&[enter]), [Action::Leave(Leaving::KeepSessions)]);
        assert_eq!(after(&[TAB, enter]), [], "Cancel");
        assert_eq!(after(&[TAB, TAB, enter]), [Action::Leave(Leaving::EndSessions)]);
        assert_eq!(after(&[NamedKey::Escape]), []);
    }

    #[test]
    fn it_says_how_many_run_and_its_buttons_fit() {
        assert!(CloseWindow::new(Some(1)).body.starts_with("1 session is running."));
        assert!(CloseWindow::new(None).body.contains("End sessions waits for the connection"));
        let mut dialog = CloseWindow::new(Some(12));
        assert!(dialog.body.starts_with("12 sessions are running."));
        dialog.layout(&frame(800));
        let rects = [Id::Cancel, Id::End, Id::Keep].map(|id| dialog.controls.rect_of(id).unwrap());
        assert!(rects[0].x >= dialog.rect.x && rects[2].right() <= dialog.rect.right());
        assert!(rects[0].right() <= rects[1].x && rects[1].right() <= rects[2].x);
    }
}
