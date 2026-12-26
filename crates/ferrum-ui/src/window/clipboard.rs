//! Copy and paste in the window (`FR-UI-009`, `docs/09` §5, `docs/11` §5): the *Copy* and
//! *Paste* commands, smart copy, copy-on-select, the primary selection on Linux (selected text
//! goes to it, the middle button pastes it), the right-click of Windows, the paste policy with its
//! confirmations (`crate::paste`), OSC 52 requests by policy (`docs/10` §3 item 4), and the notices
//! the status bar shows until the next key or click.

use ferrum_config::{Osc52Policy, RightClick};
use ferrum_project::transfer::{Part, TransferFailure};
use ferrum_proto::{ClipboardRequest, ClipboardTarget, Modes, SessionId};

use super::WindowView;
use crate::action::Action;
use crate::edit::settings::UpdateNews;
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
    /// Windows: right-click copies or pastes (`terminal.right_click`), Ctrl+V pastes.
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
    /// A clipboard read allowed to a program was too large to answer.
    AnswerTooLarge,
    /// A link's scheme may not open.
    LinkRefused(String),
    /// A `file:` link names another computer (`docs/10` §3 item 6).
    FileElsewhere,
    /// A relative path was clicked in a session whose directory is not known.
    DirectoryUnknown,
    /// The editor command needs `$EDITOR`, which is not set.
    EditorUnset,
    /// The program that opens a link did not start.
    OpenFailed,
    /// Changed settings could not be stored, so they are as before.
    SettingsNotSaved,
    /// The settings file changed meanwhile, so a change was left out.
    SettingsChangedElsewhere,
    /// The window waits for the daemon to end the sessions and closes then.
    EndsLater,
    /// Sessions that the last launch should have ended go on.
    SessionsKept,
    /// *Open link* with no link in the pane.
    NoLink,
    /// *Find* with a daemon that cannot search for this window (before protocol 1.5).
    SearchUnsupported,
    /// *Previous / next prompt* in a session with no prompt marks (OSC 133).
    NoPrompts,
    /// *Previous / next prompt* with a daemon older than protocol 1.5.
    PromptsUnsupported,
    /// A dropped or pasted path is not valid text, so it is not pasted (`docs/11` §4).
    PathNotText,
    /// A session was not moved: the project has the most sessions the settings allow, this many.
    ProjectFull(u16),
    /// A session was not started for that reason.
    NoRoomForSession(u16),
    /// Folders were not added, or a project not made: it would have more than this many.
    TooManyFolders(u16),
    /// A project was not made: its startup recipe has more sessions than this.
    RecipeTooLong(u16),
    /// The daemon started nothing for a project, and did not say why.
    NothingStarted,
    /// A dropped or pasted path cannot be quoted, as the session's shell is not known.
    ShellNotKnown,
    /// The export is done; the files in the archive.
    Exported(u32),
    /// The import is done; what was imported.
    Imported(Vec<Part>),
    /// An export or import did not happen.
    TransferFailed(TransferFailure),
    /// A version newer than this one was found (`FR-DIST-002`).
    Update(UpdateNews),
    /// This start put this version in place.
    Updated(String),
    /// This start could not put the staged version in place.
    NotUpdated,
    /// It could not, and files of both versions are in place.
    HalfUpdated,
    /// Another process is putting it in place and does not end.
    UpdateStuck,
}

impl WindowView {
    /// Uses the clipboard extras of another platform (tests; the default is the current one).
    pub fn set_clipboard_extras(&mut self, extras: ClipboardExtras) {
        self.extras = extras;
    }

    /// Shows `notice` in the status bar until the next key or click.
    pub fn notify(&mut self, notice: &Notice) {
        self.notice = Some(match notice {
            Notice::SettingsNotSaved => strings::settings::NOT_SAVED.to_owned(),
            Notice::SettingsChangedElsewhere => strings::settings::CHANGED_ELSEWHERE.to_owned(),
            Notice::EndsLater => strings::close::ENDS_LATER.to_owned(),
            Notice::SessionsKept => strings::close::SESSIONS_KEPT.to_owned(),
            Notice::CopyTruncated => strings::COPY_TRUNCATED.to_owned(),
            Notice::ClipboardFailed => strings::CLIPBOARD_FAILED.to_owned(),
            Notice::AnswerTooLarge => strings::ANSWER_TOO_LARGE.to_owned(),
            Notice::LinkRefused(scheme) => filled(strings::LINK_REFUSED, scheme),
            Notice::FileElsewhere => strings::FILE_ELSEWHERE.to_owned(),
            Notice::DirectoryUnknown => strings::DIRECTORY_UNKNOWN.to_owned(),
            Notice::EditorUnset => strings::EDITOR_UNSET.to_owned(),
            Notice::OpenFailed => strings::OPEN_FAILED.to_owned(),
            Notice::SearchUnsupported => strings::SEARCH_UNSUPPORTED.to_owned(),
            Notice::NoPrompts => strings::NO_PROMPTS.to_owned(),
            Notice::PromptsUnsupported => strings::PROMPTS_UNSUPPORTED.to_owned(),
            Notice::NoLink => strings::NO_LINK.to_owned(),
            Notice::ProjectFull(most) => filled(strings::PROJECT_FULL, most),
            Notice::NoRoomForSession(most) => filled(strings::NO_ROOM_FOR_SESSION, most),
            Notice::TooManyFolders(most) => filled(strings::TOO_MANY_FOLDERS, most),
            Notice::RecipeTooLong(most) => filled(strings::RECIPE_TOO_LONG, most),
            Notice::NothingStarted => strings::NOTHING_STARTED.to_owned(),
            Notice::PathNotText => strings::PATH_NOT_TEXT.to_owned(),
            Notice::ShellNotKnown => strings::SHELL_NOT_KNOWN.to_owned(),
            Notice::Exported(files) => filled(strings::transfer::EXPORTED, files),
            Notice::Imported(parts) => strings::transfer::imported(parts),
            Notice::TransferFailed(why) => strings::transfer::failure(*why).to_owned(),
            Notice::Update(news) => strings::settings::update_text(news).0,
            Notice::Updated(version) => {
                strings::settings::UPDATED.replace(strings::settings::A, version)
            }
            Notice::NotUpdated => strings::settings::NOT_UPDATED.to_owned(),
            Notice::HalfUpdated => strings::settings::HALF_UPDATED.to_owned(),
            Notice::UpdateStuck => strings::settings::UPDATE_STUCK.to_owned(),
        });
    }

    /// The notice the status bar shows.
    pub fn notice(&self) -> Option<&str> {
        self.notice.as_deref()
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

    /// The smart keys (`docs/09` §5), asked once the keymap has no command for the key: with
    /// `terminal.smart_copy`, Ctrl+C copies the selection when there is one; on Windows Ctrl+V
    /// pastes when no TUI has grabbed it (the alternate screen; maintainer decision Q-51). `true`
    /// when the key was taken.
    pub(super) fn smart_key(&mut self, event: &KeyEvent<'_>, out: &mut Vec<Action>) -> bool {
        if event.modifiers != Modifiers::CTRL || event.state == KeyState::Released {
            return false;
        }
        match event.key {
            Key::Char('c') if self.settings.terminal.smart_copy => {
                let copied =
                    event.state == KeyState::Pressed && self.copy(ClipboardTarget::Clipboard, out);
                if copied {
                    self.held_key = Some(event.key); // its repeats would send SIGINT
                    if let Some(view) = self.focused_view() {
                        view.clear_selection(out);
                    }
                }
                copied
            }
            Key::Char('v') if self.extras == ClipboardExtras::RightClick => {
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
    /// policy: sent at once, after a confirmation, or refused with a notice. The clipboard can come
    /// seconds after it was asked for: a confirmation never takes the place of what the user is in
    /// by then, and the paste is not done, with a notice.
    pub fn paste(&mut self, session: SessionId, text: &str, out: &mut Vec<Action>) {
        let Some(bracketing) = self.bracketing(session) else { return };
        let terminal = &self.settings.terminal;
        let confirmation =
            if terminal.paste_confirmation { Confirmation::On } else { Confirmation::Off };
        let limit_mb = terminal.paste_limit_mb.get();
        let limit = usize::from(limit_mb).saturating_mul(MEGABYTE);
        let (title, why) = match paste::check(text, bracketing, confirmation, limit) {
            Check::Send => return self.send_text(session, text, out),
            Check::TooLarge(size) => {
                let notice = filled(strings::PASTE_TOO_LARGE, megabytes(size));
                self.notice = Some(notice.replace(strings::LIMIT, &limit_mb.to_string()));
                return out.push(Action::Redraw);
            }
            Check::Lines(lines) => (filled(strings::PASTE_LINES, lines), strings::PASTE_LINES_WHY),
            Check::Large(size) => {
                (filled(strings::PASTE_LARGE, megabytes(size)), strings::PASTE_LARGE_WHY)
            }
        };
        if self.is_busy() {
            self.notice = Some(strings::PASTE_BUSY.to_owned());
            return out.push(Action::Redraw);
        }
        let confirmed = Confirmed::Paste { session, text: text.to_owned() };
        let dialog = Confirm::new((title, why.to_owned()), strings::PASTE, confirmed);
        self.open(Overlay::Confirm(Box::new(dialog)));
        out.push(Action::Redraw);
    }

    /// Sends a paste the policy lets through, encoded for the program's modes now.
    pub(super) fn send_text(&mut self, session: SessionId, text: &str, out: &mut Vec<Action>) {
        let Some(bracketing) = self.bracketing(session) else { return };
        let mut bytes = Vec::new();
        paste::encode(text, bracketing, &mut bytes);
        if let Some(view) = self.panes.view_mut(session) {
            view.send_paste(bytes, out);
        }
    }

    /// How a paste reaches the program of `session`, in its modes now.
    fn bracketing(&self, session: SessionId) -> Option<Bracketing> {
        let setting = if self.settings.terminal.bracketed_paste {
            BracketedSetting::On
        } else {
            BracketedSetting::Off
        };
        Some(Bracketing::of(self.panes.view(session)?.modes()?, setting))
    }

    /// A program's OSC 52 request, by `terminal.osc52` (`docs/10` §3 item 4): a write is done
    /// with a notice unless denied; a read is denied unless the policy asks and the user allows.
    /// A newer read of the clipboard a dialog asks about takes that read's place in it. Otherwise
    /// one question at a time, and never in place of what the user is in (`is_busy`): a
    /// read that arrives then is dropped, so it stays denied and unanswered as under the other
    /// policies (the program may ask again). The primary selection where the platform has none is
    /// an empty clipboard: a write is ignored and, with `ask`, a read answered without a question.
    pub fn clipboard_request(
        &mut self,
        session: SessionId,
        request: &ClipboardRequest,
        out: &mut Vec<Action>,
    ) {
        let policy = self.settings.terminal.osc52;
        let name = self.session_name(session);
        match request {
            ClipboardRequest::Store { target, .. } if !self.has_board(*target) => {}
            ClipboardRequest::Store { target, text } if policy != Osc52Policy::Deny => {
                out.push(Action::WriteClipboard { board: *target, text: text.as_str().to_owned() });
                self.notice = Some(filled(strings::CLIPBOARD_SET, &name));
                out.push(Action::Redraw);
            }
            ClipboardRequest::Load { request, target } if policy == Osc52Policy::Ask => {
                if !self.has_board(*target) {
                    // Nothing is read: the platform's side of that clipboard is always empty.
                    let (board, request) = (*target, *request);
                    return out.push(Action::AnswerClipboardRead { session, board, request });
                }
                let renews = |overlay: &mut Overlay| match overlay {
                    Overlay::Confirm(dialog) => dialog.renew_read((session, *target), *request),
                    _ => false,
                };
                if self.overlays().any(renews) {
                    return; // the question is the same: its answer goes to the read now waiting
                }
                if self.is_busy() {
                    return tracing::debug!("an OSC 52 read found the user busy; denied");
                }
                let title = strings::CLIPBOARD_READ.to_owned();
                let why = filled(strings::CLIPBOARD_READ_WHY, &name);
                let confirmed =
                    Confirmed::ClipboardRead { session, board: *target, request: *request };
                let dialog = Confirm::new((title, why), strings::ALLOW, confirmed);
                self.open(Overlay::Confirm(Box::new(dialog)));
                out.push(Action::Redraw);
            }
            _ => tracing::debug!("an OSC 52 request was denied by the policy"),
        }
    }

    /// Whether the platform has `board` (`docs/11` §5: the primary selection is Linux's).
    fn has_board(&self, board: ClipboardTarget) -> bool {
        board != ClipboardTarget::Primary || self.extras == ClipboardExtras::Primary
    }

    fn session_name(&self, session: SessionId) -> String {
        self.model.session(session).map_or_else(String::new, |(_, entry)| entry.name.clone())
    }
}

/// What the status bar shows, if any: the `notice` (it lasts until the next key or click), else
/// the link picked in the `focused` pane, else the hovered link under `pointer`.
pub(super) fn status_message<'a>(
    panes: &'a crate::panes::Panes,
    (focused, pointer): (Option<SessionId>, Option<crate::geometry::Point>),
    notice: Option<&'a str>,
) -> Option<&'a str> {
    let picked = || panes.view(focused?)?.picked_target();
    let hovered = || {
        let frame = panes.geometry.frame_at(pointer?)?;
        panes.view(frame.session)?.hovered_target()
    };
    notice.or_else(picked).or_else(hovered)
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
