//! Copy and paste in the window (`FR-UI-009`, `docs/09` §5, `docs/11` §5): the *Copy* and
//! *Paste* commands, smart copy, copy-on-select, the primary selection on Linux (selected text
//! goes to it, the middle button pastes it), the right-click of Windows, the paste policy with its
//! confirmations (`crate::paste`), OSC 52 requests by policy (`docs/10` §3 item 4), and the notices
//! the status bar shows until the next key or click.

use ferrum_config::{Osc52Policy, RightClick};
use ferrum_proto::{ClipboardRequest, ClipboardTarget, Modes, SessionId};

use super::WindowView;
use crate::action::Action;
use crate::input::{Key, KeyEvent, KeyState, Modifiers};
use crate::overlay::{Confirm, Confirmed, Overlay};
use crate::paste::{self, BracketedSetting, Bracketing, Check, Confirmation};
use crate::strings;
use crate::terminal::TerminalView;

/// Bytes in a megabyte, for the sizes the dialogs show and the paste limit.
const MEGABYTE: usize = 1_000_000;

/// The clipboard extras of the platform (`docs/11` §5).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ClipboardExtras {
    /// Linux: the primary selection (selected text, middle-click paste).
    Primary,
    /// Windows: right-click copies or pastes (`terminal.right_click`).
    RightClick,
    /// macOS: none.
    None,
}

impl ClipboardExtras {
    /// The extras of the platform this program was built for.
    pub const fn current() -> Self {
        if cfg!(windows) {
            Self::RightClick
        } else if cfg!(target_os = "macos") {
            Self::None
        } else {
            Self::Primary
        }
    }
}

/// A notice of the status bar.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Notice {
    /// A copy was cut at the limit.
    CopyTruncated,
    /// The clipboard could not be read or written.
    ClipboardFailed,
    /// A link's scheme may not open.
    LinkRefused(String),
    /// A dropped or pasted path is not valid text, so it is not pasted (`docs/11` §4).
    PathNotText,
}

impl WindowView {
    /// Uses the clipboard extras of another platform (tests; the default is the current one).
    pub fn set_clipboard_extras(&mut self, extras: ClipboardExtras) {
        self.extras = extras;
    }

    /// Shows `notice` in the status bar until the next key or click.
    pub fn notify(&mut self, notice: &Notice) {
        let text = match notice {
            Notice::CopyTruncated => strings::COPY_TRUNCATED.to_owned(),
            Notice::ClipboardFailed => strings::CLIPBOARD_FAILED.to_owned(),
            Notice::LinkRefused(scheme) => filled(strings::LINK_REFUSED, scheme),
            Notice::PathNotText => strings::PATH_NOT_TEXT.to_owned(),
        };
        self.notice = Some(text);
    }

    /// The next key or click ends the notice.
    pub(super) fn clear_notice(&mut self, out: &mut Vec<Action>) {
        if self.notice.take().is_some() {
            out.push(Action::Redraw);
        }
    }

    /// *Copy*: the focused pane's selection goes to the clipboard.
    pub(super) fn copy(&mut self, board: ClipboardTarget, out: &mut Vec<Action>) -> bool {
        let Some(session) = self.model.focused else { return false };
        let selected = self.panes.view(session).is_some_and(TerminalView::has_selection);
        if selected {
            out.push(Action::CopySelection { session, board });
        }
        selected
    }

    /// *Paste*: `board` is read and pasted into the focused pane.
    pub(super) fn paste_board(&mut self, board: ClipboardTarget, out: &mut Vec<Action>) {
        if let Some(session) = self.model.focused {
            out.push(Action::Paste { session, board });
        }
    }

    /// Smart copy (`docs/09` §5, `terminal.smart_copy`): Ctrl+C copies the selection when there
    /// is one, and Ctrl+V pastes while no full-screen program (the alternate screen) runs;
    /// `true` when the key was taken.
    pub(super) fn smart_key(&mut self, event: &KeyEvent<'_>, out: &mut Vec<Action>) -> bool {
        let ctrl = event.modifiers.without(Modifiers::SHIFT) == Modifiers::CTRL;
        if !self.settings.terminal.smart_copy || !ctrl || event.state == KeyState::Released {
            return false;
        }
        match event.key {
            Key::Char('c' | 'C') if self.copy(ClipboardTarget::Clipboard, out) => {
                if let Some(view) = self.focused_view() {
                    view.clear_selection(out);
                }
                true
            }
            Key::Char('v' | 'V') => {
                let free = self.terminal().is_some_and(|view| {
                    view.modes().is_some_and(|modes| !modes.modes.contains(Modes::ALT_SCREEN))
                });
                if free {
                    self.paste_board(ClipboardTarget::Clipboard, out);
                }
                free
            }
            _ => false,
        }
    }

    /// A mouse selection ended in `session`: it goes to the primary selection (Linux) and, with
    /// `terminal.copy_on_select`, to the clipboard.
    pub(super) fn selection_made(&mut self, session: SessionId, out: &mut Vec<Action>) {
        if self.extras == ClipboardExtras::Primary {
            out.push(Action::CopySelection { session, board: ClipboardTarget::Primary });
        }
        if self.settings.terminal.copy_on_select {
            out.push(Action::CopySelection { session, board: ClipboardTarget::Clipboard });
        }
    }

    /// The middle (Linux) or right (Windows) button on a pane that does not report the mouse;
    /// `true` when it copied or pasted.
    pub(super) fn clipboard_click(
        &mut self,
        session: SessionId,
        button: crate::widgets::PointerButton,
        out: &mut Vec<Action>,
    ) -> bool {
        use crate::widgets::PointerButton;
        match (button, self.extras) {
            (PointerButton::Middle, ClipboardExtras::Primary) => {
                out.push(Action::Paste { session, board: ClipboardTarget::Primary });
                true
            }
            (PointerButton::Right, ClipboardExtras::RightClick)
                if self.settings.terminal.right_click == RightClick::CopyOrPaste =>
            {
                let Some(view) = self.panes.view_mut(session) else { return false };
                if view.has_selection() {
                    // The copy goes first: the daemon answers it before the clear ends the selection.
                    out.push(Action::CopySelection { session, board: ClipboardTarget::Clipboard });
                    view.clear_selection(out);
                } else {
                    out.push(Action::Paste { session, board: ClipboardTarget::Clipboard });
                }
                true
            }
            _ => false,
        }
    }

    /// Pastes `text` (the clipboard read, or quoted dropped paths) into `session` by the paste
    /// policy: sent at once, after a confirmation, or refused with a notice.
    pub fn paste(&mut self, session: SessionId, text: &str, out: &mut Vec<Action>) {
        let Some(view) = self.panes.view(session) else { return };
        let Some(modes) = view.modes() else { return };
        let terminal = &self.settings.terminal;
        let setting =
            if terminal.bracketed_paste { BracketedSetting::On } else { BracketedSetting::Off };
        let confirmation =
            if terminal.paste_confirmation { Confirmation::On } else { Confirmation::Off };
        let bracketing = Bracketing::of(modes, setting);
        let mut bytes = Vec::new();
        let limit_mb = terminal.paste_limit_mb.get();
        let limit = usize::from(limit_mb).saturating_mul(MEGABYTE);
        let ask = match paste::check(text, bracketing, confirmation, limit) {
            Check::TooLarge(size) => {
                let notice = filled(strings::PASTE_TOO_LARGE, megabytes(size));
                self.notice = Some(notice.replace(strings::LIMIT, &limit_mb.to_string()));
                return out.push(Action::Redraw);
            }
            Check::Send => None,
            Check::Lines(lines) => {
                Some((filled(strings::PASTE_LINES, lines), strings::PASTE_LINES_WHY))
            }
            Check::Large(size) => {
                Some((filled(strings::PASTE_LARGE, megabytes(size)), strings::PASTE_LARGE_WHY))
            }
        };
        paste::encode(text, bracketing, &mut bytes);
        match ask {
            None => {
                if let Some(view) = self.panes.view_mut(session) {
                    view.send_paste(bytes, out);
                }
            }
            Some((title, why)) => {
                let confirmed = Confirmed::Paste { session, bytes };
                let dialog = Confirm::new((title, why.to_owned()), strings::PASTE, confirmed);
                self.open(Overlay::Confirm(Box::new(dialog)));
                out.push(Action::Redraw);
            }
        }
    }

    /// A program's OSC 52 request, by `terminal.osc52` (`docs/10` §3 item 4): a write is done
    /// with a notice unless denied; a read is denied unless the policy asks and the user allows.
    pub fn clipboard_request(
        &mut self,
        session: SessionId,
        request: &ClipboardRequest,
        out: &mut Vec<Action>,
    ) {
        let policy = self.settings.terminal.osc52;
        let name = self.session_name(session);
        match request {
            ClipboardRequest::Store { target, text } if policy != Osc52Policy::Deny => {
                out.push(Action::WriteClipboard { board: *target, text: text.as_str().to_owned() });
                self.notice = Some(filled(strings::CLIPBOARD_SET, &name));
                out.push(Action::Redraw);
            }
            ClipboardRequest::Load { target } if policy == Osc52Policy::Ask => {
                if self.layers.overlay.is_some() {
                    return; // one question at a time: an unanswered read stays denied
                }
                let title = strings::CLIPBOARD_READ.to_owned();
                let why = filled(strings::CLIPBOARD_READ_WHY, &name);
                let confirmed = Confirmed::ClipboardRead { session, board: *target };
                let dialog = Confirm::new((title, why), strings::ALLOW, confirmed);
                self.open(Overlay::Confirm(Box::new(dialog)));
                out.push(Action::Redraw);
            }
            _ => tracing::debug!("an OSC 52 request was denied by the policy"),
        }
    }

    fn session_name(&self, session: SessionId) -> String {
        self.model.session(session).map_or_else(String::new, |(_, entry)| entry.name.clone())
    }
}

/// The hovered link under `pointer` or the `notice` the status bar shows, if any.
pub(super) fn status_message<'a>(
    panes: &'a crate::panes::Panes,
    pointer: Option<crate::geometry::Point>,
    notice: Option<&'a str>,
) -> Option<&'a str> {
    let hovered = pointer.and_then(|point| panes.geometry.frame_at(point)).map(|f| f.session);
    let link = hovered.and_then(|session| panes.view(session)?.hovered_target());
    link.or(notice)
}

fn filled(template: &str, value: impl std::fmt::Display) -> String {
    let mut out = String::new();
    strings::fill(template, value, &mut out);
    out
}

/// `bytes` in MB with one decimal.
fn megabytes(bytes: usize) -> String {
    #[allow(clippy::cast_precision_loss, reason = "a size shown with one decimal")]
    let size = bytes as f64 / MEGABYTE as f64;
    format!("{size:.1}")
}
