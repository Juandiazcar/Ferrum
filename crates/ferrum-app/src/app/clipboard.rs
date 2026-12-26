//! The window's selection, clipboard, drop and link actions (WP-11), with the daemon (protocol
//! 1.4) and the IPC thread's chores (`ipc::desk`): a copy asks the daemon for the selection's
//! text and puts it on the clipboard; a paste reads the clipboard (an image is saved as a clip
//! and its path pasted, `FR-UI-011`) and hands the text to the window's paste policy; dropped
//! paths are quoted for the session's shell (`FR-UI-010`); OSC 52 requests go to the window's
//! policy and an allowed read is always answered; the text inputs copy and paste through the same
//! chores (`docs/02` §7); a link opens when its scheme is allowed (`docs/10` §3 items 6 and 7).

use std::path::PathBuf;
use std::time::Instant;

use ferrum_platform::clipboard::Board;
use ferrum_proto::{
    CLIPBOARD_MINOR, ClientMessage, ClipboardTarget, DaemonMessage, SessionId, Text,
};
use ferrum_ui::quote::{ShellKind, quote_for_any, quote_paths};
use ferrum_ui::{Action, InputId};

use super::App;
use crate::ipc::{DeskChore, MAX_DESK_CHORES, Pasted};

/// Most bytes of clipboard an OSC 52 read is answered with: their base64 is the 1 MB of payload
/// `docs/10` §3 item 4 allows, and `ferrum-vt` cuts a longer answer without a word.
const MAX_ANSWER_BYTES: usize = 1_000_000 / 4 * 3;

/// What a clipboard read is for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum ReadFor {
    /// Pasted into the session.
    Paste(SessionId),
    /// The answer to the session's program's OSC 52 read of this number.
    Answer(SessionId, u64),
    /// Pasted into the text input that asked (`docs/02` §7).
    Input(InputId),
}

/// The clipboard requests waiting for an answer.
#[derive(Debug, Default)]
pub(crate) struct Clip {
    /// Reads waiting for the IPC thread (at most [`MAX_DESK_CHORES`]).
    reads: Vec<(u64, ReadFor)>,
    /// Copies waiting for the daemon's `SelectionText` (at most [`MAX_DESK_CHORES`]).
    copies: Vec<(u64, Board)>,
    /// The paths dropped in this turn of the event loop, and where the first one was dropped.
    drops: Vec<PathBuf>,
    drop_at: Option<ferrum_ui::Point>,
}

impl Clip {
    /// One path of a drop; `at` tells where, asked for the first one only (on X11 it is a round
    /// trip to the server).
    pub(super) fn drop_path(
        &mut self,
        path: PathBuf,
        at: impl FnOnce() -> Option<ferrum_ui::Point>,
    ) {
        if self.drops.is_empty() {
            self.drop_at = at();
        }
        self.drops.push(path);
    }

    /// The paths dropped in this turn and where, if any.
    pub(super) fn take_drops(&mut self) -> Option<(Vec<PathBuf>, Option<ferrum_ui::Point>)> {
        (!self.drops.is_empty()).then(|| (std::mem::take(&mut self.drops), self.drop_at.take()))
    }

    /// The connection ended: copies waiting for the daemon get no answer, and reads for its
    /// sessions are dropped (another daemon gives their numbers to its own, A-08).
    fn disconnected(&mut self) {
        self.copies.clear();
        self.reads.retain(|(_, purpose)| matches!(purpose, ReadFor::Input(_)));
    }
}

impl App {
    /// Runs a WP-11 action; the others come back.
    pub(super) fn clipboard_action(&mut self, action: Action) -> Option<Action> {
        match action {
            Action::Select { session, action } => {
                self.send(&ClientMessage::SelectStable { session_id: session, action });
            }
            Action::CopySelection { session, board } => self.copy(session, board),
            Action::Paste { session, board } => self.read(board, ReadFor::Paste(session)),
            Action::AnswerClipboardRead { session, board, request } => {
                self.read(board, ReadFor::Answer(session, request));
            }
            Action::WriteClipboard { board, text } => self.write(board_of(board), text),
            Action::CopyText(text) => self.write(Board::Clipboard, text),
            Action::PasteText(input) => {
                self.read(ClipboardTarget::Clipboard, ReadFor::Input(input));
            }
            Action::DropOnPane { session, paths } => self.drop_on(session, &paths),
            Action::OpenLink { session, link } => self.open_link(session, &link),
            Action::AutoScroll(delay) => self.pending.auto_scroll_at = Some(Instant::now() + delay),
            other => return Some(other),
        }
        None
    }

    /// Whether the daemon speaks the selection and clipboard messages (protocol 1.4).
    fn speaks_clipboard(&self) -> bool {
        self.protocol_minor.is_some_and(|minor| minor >= CLIPBOARD_MINOR)
    }

    /// Asks the daemon for the text of `session`'s selection (protocol 1.4).
    fn copy(&mut self, session: SessionId, board: ClipboardTarget) {
        if !self.speaks_clipboard() {
            return tracing::debug!("the daemon is older than the selection messages");
        }
        if self.state.is_frozen {
            return; // it would not be sent, and no answer would end the wait
        }
        if self.clip.copies.len() >= MAX_DESK_CHORES {
            return tracing::warn!("the daemon has not answered the earlier copies");
        }
        let request = self.next_id();
        self.clip.copies.push((request, board_of(board)));
        self.send(&ClientMessage::CopySelection { session_id: session, request });
    }

    fn read(&mut self, board: ClipboardTarget, purpose: ReadFor) {
        // Only a paste of the clipboard may paste an image (`FR-UI-011`).
        let images = matches!(purpose, ReadFor::Paste(_))
            && board == ClipboardTarget::Clipboard
            && self.settings.terminal.paste_images;
        let clips = images.then(|| self.clips_dir.clone());
        let token = self.next_id();
        let is_asked = self.clip.reads.len() < MAX_DESK_CHORES
            && self.ipc.desk(DeskChore::Read { token, board: board_of(board), clips });
        if is_asked {
            self.clip.reads.push((token, purpose));
        } else {
            self.finish_read(purpose, Pasted::Failed);
        }
    }

    /// Puts `text` on `board`; a notice says so when the IPC thread is too far behind.
    fn write(&mut self, board: Board, text: String) {
        if !self.ipc.desk(DeskChore::Write { board, text }) {
            self.clipboard_failed();
        }
    }

    /// A daemon message of WP-11: a copy's text, or a program's OSC 52 request.
    pub(super) fn clipboard_message(&mut self, message: &DaemonMessage) {
        match message {
            DaemonMessage::SelectionText { request, text, is_truncated } => {
                let Some(at) = self.clip.copies.iter().position(|(r, _)| r == request) else {
                    return;
                };
                let (_, board) = self.clip.copies.remove(at);
                if let Some(notice) = copy_notice((text.as_str(), *is_truncated)) {
                    self.notify(&notice);
                }
                // Nothing to copy: the clipboard keeps what it had.
                if !text.as_str().is_empty() {
                    self.write(board, text.as_str().to_owned());
                }
            }
            DaemonMessage::Clipboard { session_id, request } => {
                if let Some(window) = &mut self.window {
                    window.view.clipboard_request(*session_id, request, &mut self.actions);
                }
            }
            _ => {}
        }
    }

    /// The IPC thread read a clipboard for request `token`, of whichever window.
    pub(super) fn pasted(&mut self, token: u64, pasted: Pasted) {
        let mut pasted = Some(pasted);
        self.each_window(&mut |app| {
            if let Some(at) = app.clip.reads.iter().position(|(t, _)| *t == token)
                && let Some(pasted) = pasted.take()
            {
                let (_, purpose) = app.clip.reads.remove(at);
                app.finish_read(purpose, pasted);
            }
        });
    }

    /// Hands what a read gave to who asked for it.
    fn finish_read(&mut self, purpose: ReadFor, pasted: Pasted) {
        match (purpose, pasted) {
            (ReadFor::Answer(session, request), pasted) => self.answer(session, request, pasted),
            (_, Pasted::Failed) => self.clipboard_failed(),
            (ReadFor::Paste(session), Pasted::Image(path)) => self.drop_on(session, &[path]),
            (ReadFor::Paste(session), Pasted::Text(text)) if !text.is_empty() => {
                if let Some(window) = &mut self.window {
                    window.view.paste(session, &text, &mut self.actions);
                }
            }
            (ReadFor::Input(input), Pasted::Text(text)) => {
                if let Some(window) = &mut self.window {
                    window.view.paste_text(input, &text, &mut self.actions);
                }
            }
            _ => {} // nothing to paste
        }
    }

    /// Answers the read `request` of `session`'s program, which waits for it: always, and never
    /// with a part of the clipboard (empty and a notice instead).
    fn answer(&mut self, session: SessionId, request: u64, pasted: Pasted) {
        // Only a 1.4 daemon knows the reply; an older one would close the connection on it
        // (`docs/10` §2), and only its program can be waiting (A-08).
        if !self.speaks_clipboard() {
            return tracing::debug!("the daemon is older than the clipboard messages");
        }
        let text = match pasted {
            Pasted::Text(text) if text.len() <= MAX_ANSWER_BYTES => text,
            Pasted::Text(_) => {
                self.notify(&ferrum_ui::Notice::AnswerTooLarge);
                String::new()
            }
            Pasted::Failed => {
                self.clipboard_failed();
                String::new()
            }
            Pasted::Image(_) | Pasted::Nothing => String::new(),
        };
        let text = Text::new(text);
        self.send(&ClientMessage::ClipboardReply { session_id: session, request, text });
    }

    /// Dropped paths, quoted for `session`'s shell and separated by spaces, pasted into it.
    fn drop_on(&mut self, session: SessionId, paths: &[PathBuf]) {
        // The program that started, never the profile of its name: that may be another by now.
        let shell = self.state.program_of(session).map(ShellKind::of_program);
        let text = match quoted(shell, paths) {
            Ok(text) => text,
            Err(notice) => return self.notify(&notice),
        };
        if let Some(window) = &mut self.window {
            window.view.paste(session, &text, &mut self.actions);
        }
    }

    pub(super) fn notify(&mut self, notice: &ferrum_ui::Notice) {
        if let Some(window) = &mut self.window {
            window.view.notify(notice);
            window.window.request_redraw();
        }
    }

    /// The clipboard could not be written.
    pub(super) fn clipboard_failed(&mut self) {
        self.notify(&ferrum_ui::Notice::ClipboardFailed);
    }

    /// The program that opens a link did not start.
    pub(super) fn launch_failed(&mut self) {
        self.notify(&ferrum_ui::Notice::OpenFailed);
    }

    /// The connection ended.
    pub(super) fn clipboard_disconnected(&mut self) {
        self.clip.disconnected();
    }
}

/// `paths` quoted for `shell` and separated by spaces, or what to say instead: one that is not
/// valid text is refused rather than changed (`docs/11` §4: never a lossy string), and so is one
/// that a shell the daemon did not tell (before protocol 1.10) could run a part of.
fn quoted(shell: Option<ShellKind>, paths: &[PathBuf]) -> Result<String, ferrum_ui::Notice> {
    let texts: Option<Vec<&str>> = paths.iter().map(|path| path.to_str()).collect();
    let texts = texts.ok_or(ferrum_ui::Notice::PathNotText)?;
    match shell {
        Some(shell) => Ok(quote_paths(shell, texts)),
        None => quote_for_any(&texts).ok_or(ferrum_ui::Notice::ShellNotKnown),
    }
}

fn board_of(target: ClipboardTarget) -> Board {
    match target {
        ClipboardTarget::Primary => Board::Primary,
        _ => Board::Clipboard,
    }
}

mod links;

/// What to say of a copy's `(text, is_truncated)`: one the daemon refused comes empty and cut, one
/// whose selection ended meanwhile empty and whole.
fn copy_notice(copy: (&str, bool)) -> Option<ferrum_ui::Notice> {
    match copy {
        ("", true) => Some(ferrum_ui::Notice::ClipboardFailed),
        (_, true) => Some(ferrum_ui::Notice::CopyTruncated),
        (_, false) => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// B-2, `docs/11` §4: a path that is not valid text is refused, never pasted changed.
    #[test]
    fn a_path_that_is_not_text_is_refused_not_changed() {
        let good = [PathBuf::from("/tmp/a b"), PathBuf::from("/tmp/c")];
        let shell = Some(ShellKind::Posix);
        assert_eq!(quoted(shell, &good).as_deref(), Ok("'/tmp/a b' '/tmp/c'"));
        let crafted = [PathBuf::from("/tmp/$(touch y)")];
        assert_eq!(quoted(None, &crafted), Err(ferrum_ui::Notice::ShellNotKnown));
        #[cfg(unix)]
        let bad = {
            use std::os::unix::ffi::OsStrExt as _;
            PathBuf::from(std::ffi::OsStr::from_bytes(b"/tmp/\xff.txt"))
        };
        #[cfg(windows)]
        let bad = {
            use std::os::windows::ffi::OsStringExt as _;
            PathBuf::from(std::ffi::OsString::from_wide(&[0x43, 0x3a, 0x5c, 0xd800]))
        };
        assert_eq!(quoted(shell, &[good[0].clone(), bad]), Err(ferrum_ui::Notice::PathNotText));
    }

    /// A copy the daemon refuses says so, as a cut one does; one whose selection ended does not.
    #[test]
    fn a_refused_copy_and_a_cut_one_say_so() {
        use ferrum_ui::Notice;
        assert_eq!(copy_notice(("", true)), Some(Notice::ClipboardFailed));
        assert_eq!(copy_notice(("part", true)), Some(Notice::CopyTruncated));
        assert_eq!((copy_notice(("", false)), copy_notice(("all", false))), (None, None));
    }

    /// Finding 34: where a drop happened is asked once, however many files it has.
    #[test]
    fn a_drop_of_several_files_asks_for_its_place_once() {
        let mut clip = Clip::default();
        let mut asked = 0;
        for name in ["a", "b", "c"] {
            clip.drop_path(name.into(), || {
                asked += 1;
                Some(ferrum_ui::Point::new(asked, 0))
            });
        }
        let (paths, at) = clip.take_drops().unwrap();
        assert_eq!((paths.len(), at), (3, Some(ferrum_ui::Point::new(1, 0))));
    }

    /// Finding 10: a paste being read never reaches a session of the next daemon; one for a text
    /// input is the window's and goes on.
    #[test]
    fn a_disconnect_drops_the_reads_of_its_sessions() {
        let purposes = [
            ReadFor::Paste(SessionId(1)),
            ReadFor::Input(InputId::default()),
            ReadFor::Answer(SessionId(1), 9),
        ];
        let mut clip = Clip { reads: (0..).zip(purposes).collect(), ..Clip::default() };
        clip.disconnected();
        assert_eq!(clip.reads, [(1, ReadFor::Input(InputId::default()))]);
    }
}
