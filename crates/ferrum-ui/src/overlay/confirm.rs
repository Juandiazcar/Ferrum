//! A confirmation dialog (`docs/02` §7 `Dialog`): a title, the reason, *Cancel* and the main
//! button. It asks before a multi-line paste into a program without bracketed paste, a paste over
//! 1 MB (`docs/09` §5, §12), and before a program reads the clipboard under the OSC 52 `ask`
//! policy (`docs/10` §3 item 4). `Enter` on the focused button acts, `Esc` cancels (`docs/09`
//! §10). The user asked for the paste, so its main button has the keyboard when it opens; a
//! program asked for the read, so there *Cancel* has it.
//!
//! Both can come up while the user types for the shell (a program asks at any moment, a slow
//! clipboard comes late), so no key but `Esc` does anything until the keyboard was quiet for
//! [`READ_QUIET`] or [`PASTE_QUIET`], counted from the opening and again from each key ignored,
//! and no click on the main button until that long after the opening. From then on text typed
//! means that the user is still typing: it denies the read, and starts the paste's quiet time
//! again. No text typed here reaches the program, and the repeats of a held key do nothing.
//! Times are compared when an event comes; nothing wakes up for them.

use std::time::{Duration, Instant};

use ferrum_proto::{ClipboardTarget, SessionId};
use ferrum_render::Rect;

use crate::action::Action;
use crate::draw::{Canvas, TextSize, TextStyleSpec, UiText};
use crate::geometry::Point;
use crate::input::{Key, KeyEvent, KeyState, Modifiers, NamedKey};
use crate::strings;
use crate::tokens;
use crate::widgets::form::{self, ButtonLook, Element};

use super::controls::{Controls, KeyUse};
use super::sheet::Sheet;
use super::{Ctx, Frame, Reply};

/// How long the keyboard has to be quiet before a key answers a program's read (`docs/10` §3
/// item 4: the user approves each request): longer than the pauses of somebody typing, who may
/// have `Tab` and `Enter` under way for the shell when the dialog comes up.
pub(crate) const READ_QUIET: Duration = Duration::from_secs(1);

/// The same before a paste is confirmed. The user asked for it, but the clipboard can come seconds
/// later: longer than the time between two keys typed in a row, short for who waits for it.
pub(crate) const PASTE_QUIET: Duration = Duration::from_millis(500);

/// What the main button does.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Confirmed {
    /// Pastes this text into the session, encoded for its modes at that moment.
    Paste {
        /// The session.
        session: SessionId,
        /// The text.
        text: String,
    },
    /// Lets the session's program read the clipboard.
    ClipboardRead {
        /// The session.
        session: SessionId,
        /// Which clipboard.
        board: ClipboardTarget,
        /// The number of the read the dialog asks about.
        request: u64,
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
    /// When it began to ask.
    asked: Instant,
    /// When it began to ask or a key was last ignored: the keyboard is quiet since then.
    quiet_since: Instant,
}

impl Confirm {
    /// A dialog titled `title`, saying `body`, whose `button` does `confirmed`.
    pub(crate) fn new(
        (title, body): (String, String),
        button: &'static str,
        confirmed: Confirmed,
    ) -> Self {
        let mut controls = Controls::default();
        controls.ui.focused = Some(match confirmed {
            Confirmed::Paste { .. } => Id::Main,
            Confirmed::ClipboardRead { .. } => Id::Cancel,
        });
        let (rect, now) = (Rect::default(), Instant::now());
        Self { title, body, button, confirmed, rect, controls, asked: now, quiet_since: now }
    }

    /// As if `time` had passed.
    #[cfg(test)]
    pub(crate) fn age(&mut self, time: Duration) {
        self.asked = self.asked.checked_sub(time).unwrap();
        self.quiet_since = self.quiet_since.checked_sub(time).unwrap();
    }

    /// The session it is about.
    pub(crate) fn session(&self) -> SessionId {
        match self.confirmed {
            Confirmed::Paste { session, .. } | Confirmed::ClipboardRead { session, .. } => session,
        }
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
        let mut elements = vec![sheet.title(&self.title)];
        elements.extend(lines.into_iter().map(|text| Element::Label {
            rect: rows.next_row(),
            text,
            style,
        }));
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
        // Not even the keyboard moves there: the click was for what the dialog covered.
        if self.controls.hit(point) == Some(Id::Main) && self.asked.elapsed() < self.quiet() {
            return Reply::Keep;
        }
        match self.controls.press(point) {
            Some(id) => self.activate(id, ctx),
            None => Reply::Keep,
        }
    }

    pub(super) fn key(&mut self, event: &KeyEvent<'_>, ctx: &mut Ctx<'_>) -> Reply {
        if event.state == KeyState::Pressed && event.key == Key::Named(NamedKey::Escape) {
            return Reply::Close;
        }
        if event.state == KeyState::Released || self.is_early() || event.state == KeyState::Repeated
        {
            return Reply::Keep;
        }
        let is_read = matches!(self.confirmed, Confirmed::ClipboardRead { .. });
        // Space is a button's key too: it confirms a paste, but answers no program's read.
        if types_text(event) && (is_read || event.key != Key::Char(' ')) {
            return self.typed();
        }
        match self.controls.key(event, |_| false) {
            KeyUse::Close => Reply::Close,
            KeyUse::Activate => {
                self.controls.ui.focused.map_or(Reply::Keep, |id| self.activate(id, ctx))
            }
            KeyUse::Moved | KeyUse::Other => Reply::Keep,
        }
    }

    /// How long the keyboard has to be quiet before a key counts.
    fn quiet(&self) -> Duration {
        match self.confirmed {
            Confirmed::Paste { .. } => PASTE_QUIET,
            Confirmed::ClipboardRead { .. } => READ_QUIET,
        }
    }

    /// Whether a key now comes before the keyboard was quiet; the quiet time starts again then.
    pub(super) fn is_early(&mut self) -> bool {
        let now = Instant::now();
        let is_early = now.duration_since(self.quiet_since) < self.quiet();
        if is_early {
            self.quiet_since = now;
        }
        is_early
    }

    /// Text was typed (by a key or an input method): the user is typing, not answering.
    pub(super) fn typed(&mut self) -> Reply {
        if self.is_early() {
            return Reply::Keep;
        }
        match self.confirmed {
            Confirmed::ClipboardRead { .. } => Reply::Close,
            Confirmed::Paste { .. } => {
                self.quiet_since = Instant::now();
                Reply::Keep
            }
        }
    }

    /// The program of `session` asked again to read `board`: the dialog is about that read now, the
    /// one that is waiting, and it asks anew (the quiet time starts again). `false` when the dialog asks something else.
    pub(crate) fn renew_read(
        &mut self,
        (session, board): (SessionId, ClipboardTarget),
        number: u64,
    ) -> bool {
        match &mut self.confirmed {
            Confirmed::ClipboardRead { session: of, board: from, request }
                if (*of, *from) == (session, board) =>
            {
                *request = number;
                self.asked = Instant::now();
                self.quiet_since = self.asked;
                true
            }
            _ => false,
        }
    }

    fn activate(&mut self, id: Id, ctx: &mut Ctx<'_>) -> Reply {
        match &mut self.confirmed {
            _ if id == Id::Cancel => {}
            Confirmed::Paste { session, text } => {
                return Reply::Paste { session: *session, text: std::mem::take(text) };
            }
            Confirmed::ClipboardRead { session, board, request } => {
                let (session, board, request) = (*session, *board, *request);
                ctx.out.push(Action::AnswerClipboardRead { session, board, request });
            }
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

/// Whether `event` types a printable character.
fn types_text(event: &KeyEvent<'_>) -> bool {
    let mods = event.modifiers;
    event.printable_text().is_some()
        && !mods.contains(Modifiers::CTRL)
        && !mods.contains(Modifiers::SUPER)
}

/// `text` in lines of at most `width` pixels, cut between words (inside one only when it is
/// longer than a line, as a session's name can be).
fn wrapped(text: &str, ui: &UiText, width: u32) -> Vec<String> {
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::layout::Platform;
    use crate::overlay::tests::frame;

    fn dialog() -> Confirm {
        let confirmed = Confirmed::Paste { session: SessionId(4), text: "a\nb".into() };
        let mut dialog = Confirm::new(("Paste 2 lines?".into(), "why".into()), "Paste", confirmed);
        dialog.layout(&frame(800));
        dialog.age(PASTE_QUIET);
        dialog
    }

    fn read() -> Confirm {
        let (session, board) = (SessionId(4), ClipboardTarget::Clipboard);
        let confirmed = Confirmed::ClipboardRead { session, board, request: 7 };
        let mut dialog = Confirm::new(("Allow?".into(), "why".into()), "Allow", confirmed);
        dialog.layout(&frame(800));
        dialog
    }

    /// B1: a click on *Allow* as the dialog comes up is an accident, and leaves the keyboard on
    /// *Cancel*; one on *Cancel* always counts.
    #[test]
    fn a_click_allows_only_after_the_quiet_time() {
        let click = |dialog: &mut Confirm, id, out: &mut Vec<Action>| {
            let rect = dialog.controls.rect_of(id).unwrap();
            let ctx = &mut Ctx { platform: Platform::Other, out };
            dialog.click(Point::new(rect.x + 1, rect.y + 1), ctx)
        };
        let mut out = Vec::new();
        assert!(matches!(click(&mut read(), Id::Cancel, &mut out), Reply::Close));
        let mut dialog = read();
        assert!(matches!(click(&mut dialog, Id::Main, &mut out), Reply::Keep));
        assert_eq!((dialog.controls.ui.focused, out.as_slice()), (Some(Id::Cancel), &[][..]));
        dialog.age(READ_QUIET);
        assert!(matches!(click(&mut dialog, Id::Main, &mut out), Reply::Close));
        assert!(matches!(out[..], [Action::AnswerClipboardRead { request: 7, .. }]));
    }

    fn key(dialog: &mut Confirm, named: NamedKey, out: &mut Vec<Action>) -> Reply {
        let event = KeyEvent::press(Key::Named(named), Modifiers::NONE);
        dialog.key(&event, &mut Ctx { platform: Platform::Other, out })
    }

    #[test]
    fn enter_confirms_and_escape_cancels() {
        let mut out = Vec::new();
        let reply = key(&mut dialog(), NamedKey::Enter, &mut out);
        assert!(
            matches!(reply, Reply::Paste { session: SessionId(4), text } if text == "a\nb"),
            "the paste's button has the keyboard"
        );
        assert!(matches!(key(&mut dialog(), NamedKey::Escape, &mut out), Reply::Close));
        assert_eq!(out, []);
        let mut tabbed = dialog();
        let _moved = key(&mut tabbed, NamedKey::Tab, &mut out);
        assert!(matches!(key(&mut tabbed, NamedKey::Enter, &mut out), Reply::Close));
        assert_eq!(out, [], "Tab moved to Cancel");
    }

    /// Long texts and session names wrap inside the dialog instead of being cut at its edge.
    #[test]
    fn a_long_body_wraps_inside_the_dialog() {
        use ferrum_render::Glyphs;
        use ferrum_render::font::{Family, Fonts};
        let mut text = UiText::default();
        let glyphs = Glyphs::new(Fonts::new(Family::Embedded, None).unwrap(), 1 << 20);
        let frame = frame(800);
        text.update(&glyphs, frame.scale).unwrap();
        let frame = Frame { text: &text, ..frame };
        for body in [strings::PASTE_LINES_WHY.to_owned(), format!("{} asks", "n".repeat(128))] {
            let confirmed = Confirmed::ClipboardRead {
                session: SessionId(1),
                board: ClipboardTarget::Clipboard,
                request: 7,
            };
            let mut dialog = Confirm::new(("t".into(), body.clone()), "Allow", confirmed);
            dialog.layout(&frame);
            let mut shown = String::new();
            for element in dialog.controls.elements.iter().skip(1) {
                if let Element::Label { rect, text: line, .. } = element {
                    assert!(text.width(line, TextSize::Body) <= rect.width, "{line}");
                    assert!(rect.bottom() <= dialog.rect.bottom());
                    shown.push_str(line);
                }
            }
            assert_eq!(shown.replace(' ', ""), body.replace(' ', ""), "nothing is lost");
        }
    }
}
