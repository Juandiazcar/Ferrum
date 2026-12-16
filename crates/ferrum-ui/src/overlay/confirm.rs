//! A confirmation dialog (`docs/02` §7 `Dialog`): a title, one line saying why, *Cancel* and the
//! main button. It asks before a multi-line paste into a program without bracketed paste, a
//! paste over 1 MB (`docs/09` §5, §12), and before a program reads the clipboard under the OSC 52
//! `ask` policy (`docs/10` §3 item 4). `Enter` on the focused button acts, `Esc` cancels
//! (`docs/09` §10); the main button has the keyboard when it opens.

use ferrum_proto::{ClipboardTarget, SessionId};
use ferrum_render::Rect;

use crate::action::Action;
use crate::draw::{Canvas, TextSize, TextStyleSpec};
use crate::geometry::Point;
use crate::input::KeyEvent;
use crate::strings;
use crate::tokens;
use crate::widgets::form::{self, ButtonLook, Element};

use super::controls::{Controls, KeyUse};
use super::sheet::Sheet;
use super::{Ctx, Frame, Reply};

/// Rows of the body: the line saying why.
const BODY_ROWS: usize = 1;

/// What the main button does.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Confirmed {
    /// Sends these encoded paste bytes to the session.
    Paste {
        /// The session.
        session: SessionId,
        /// The bytes, encoded for the session's modes.
        bytes: Vec<u8>,
    },
    /// Lets the session's program read the clipboard.
    ClipboardRead {
        /// The session.
        session: SessionId,
        /// Which clipboard.
        board: ClipboardTarget,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Id {
    Cancel,
    Main,
}

/// A confirmation dialog.
#[derive(Debug)]
pub(crate) struct Confirm {
    title: String,
    body: String,
    button: &'static str,
    confirmed: Confirmed,
    pub(super) rect: Rect,
    controls: Controls<Id>,
}

impl Confirm {
    /// A dialog titled `title`, saying `body`, whose `button` does `confirmed`.
    pub(crate) fn new(
        (title, body): (String, String),
        button: &'static str,
        confirmed: Confirmed,
    ) -> Self {
        let mut controls = Controls::default();
        controls.ui.focused = Some(Id::Main);
        Self { title, body, button, confirmed, rect: Rect::default(), controls }
    }

    pub(super) fn layout(&mut self, frame: &Frame<'_>) {
        let sheet = Sheet::new(frame, BODY_ROWS, frame.step(16));
        self.rect = sheet.rect;
        let style = TextStyleSpec {
            size: TextSize::Body,
            weight: tokens::WEIGHT_BODY,
            color: ferrum_render::Rgb::BLACK,
        };
        let body = Element::Label { rect: sheet.rows().next_row(), text: self.body.clone(), style };
        let mut elements = vec![sheet.title(&self.title), body];
        elements.extend(sheet.buttons(frame, (Id::Cancel, Id::Main), self.button));
        self.controls.elements = elements;
    }

    pub(super) fn hover(&mut self, point: Point) -> bool {
        self.controls.hover(point)
    }

    pub(super) fn release(&mut self) -> bool {
        self.controls.release()
    }

    pub(super) fn click(&mut self, point: Point, ctx: &mut Ctx<'_>) -> Reply {
        match self.controls.press(point) {
            Some(id) => self.activate(id, ctx),
            None => Reply::Keep,
        }
    }

    pub(super) fn key(&mut self, event: &KeyEvent<'_>, ctx: &mut Ctx<'_>) -> Reply {
        match self.controls.key(event, |_| false) {
            KeyUse::Close => Reply::Close,
            KeyUse::Activate => {
                self.controls.ui.focused.map_or(Reply::Keep, |id| self.activate(id, ctx))
            }
            KeyUse::Moved | KeyUse::Other => Reply::Keep,
        }
    }

    fn activate(&mut self, id: Id, ctx: &mut Ctx<'_>) -> Reply {
        if id == Id::Main {
            ctx.out.push(match &self.confirmed {
                Confirmed::Paste { session, bytes } => {
                    Action::Input { session: *session, bytes: bytes.clone() }
                }
                Confirmed::ClipboardRead { session, board } => {
                    Action::AnswerClipboardRead { session: *session, board: *board }
                }
            });
        }
        Reply::Close
    }

    pub(super) fn paint(&self, canvas: &mut Canvas<'_, '_>) {
        form::panel(canvas, self.rect);
        let chrome = canvas.theme.chrome;
        for element in &self.controls.elements {
            match element {
                Element::Label { rect, text, style } => {
                    let style = TextStyleSpec { color: chrome.text, ..*style };
                    canvas.text(text, rect.x, *rect, style);
                }
                Element::Control { rect, id: Id::Cancel } => {
                    let look = self.controls.look(Id::Cancel, ButtonLook::Plain);
                    form::button(canvas, *rect, strings::CANCEL, look);
                }
                Element::Control { rect, id: Id::Main } => {
                    let look = self.controls.look(Id::Main, ButtonLook::Primary);
                    form::button(canvas, *rect, self.button, look);
                }
            }
        }
        self.controls.paint_ring(canvas, |_| false);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::input::{Key, Modifiers, NamedKey};
    use crate::layout::Platform;
    use crate::overlay::tests::frame;

    fn dialog() -> Confirm {
        let confirmed = Confirmed::Paste { session: SessionId(4), bytes: b"a\rb".to_vec() };
        let mut dialog = Confirm::new(("Paste 2 lines?".into(), "why".into()), "Paste", confirmed);
        dialog.layout(&frame(800));
        dialog
    }

    fn key(dialog: &mut Confirm, named: NamedKey, out: &mut Vec<Action>) -> Reply {
        let event = KeyEvent::press(Key::Named(named), Modifiers::NONE);
        dialog.key(&event, &mut Ctx { platform: Platform::Other, out })
    }

    #[test]
    fn enter_confirms_and_escape_cancels() {
        let mut out = Vec::new();
        assert!(matches!(key(&mut dialog(), NamedKey::Enter, &mut out), Reply::Close));
        assert_eq!(out, [Action::Input { session: SessionId(4), bytes: b"a\rb".to_vec() }]);
        out.clear();
        assert!(matches!(key(&mut dialog(), NamedKey::Escape, &mut out), Reply::Close));
        assert_eq!(out, []);
        let mut tabbed = dialog();
        let _moved = key(&mut tabbed, NamedKey::Tab, &mut out);
        assert!(matches!(key(&mut tabbed, NamedKey::Enter, &mut out), Reply::Close));
        assert_eq!(out, [], "Tab moved to Cancel");
    }
}
