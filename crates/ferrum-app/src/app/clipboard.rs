//! The window's selection, clipboard, drop and link actions (WP-11), with the daemon (protocol
//! 1.4) and the IPC thread's chores (`ipc::desk`): a copy asks the daemon for the selection's
//! text and puts it on the clipboard; a paste reads the clipboard (an image is saved as a clip
//! and its path pasted, `FR-UI-011`) and hands the text to the window's paste policy; dropped
//! paths are quoted for the session's shell (`FR-UI-010`); OSC 52 requests go to the window's
//! policy and an allowed read is answered; a link opens when its scheme is allowed
//! (`docs/10` §3 items 6 and 7).

use std::path::PathBuf;
use std::time::{Instant, SystemTime};

use ferrum_platform::clipboard::Board;
use ferrum_proto::{
    CLIPBOARD_MINOR, ClientMessage, ClipboardTarget, DaemonMessage, SessionId, Text,
};
use ferrum_ui::Action;
use ferrum_ui::quote::{ShellKind, quote_paths};

use super::App;
use crate::ipc::{DeskChore, MAX_DESK_CHORES, Pasted};

/// What a clipboard read is for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum ReadFor {
    /// Pasted into the session.
    Paste(SessionId),
    /// The answer to the session's program's OSC 52 read.
    Answer(SessionId),
}

/// The clipboard requests waiting for an answer.
#[derive(Debug, Default)]
pub(crate) struct Clip {
    /// Reads waiting for the IPC thread (at most [`MAX_DESK_CHORES`]).
    reads: Vec<(u64, ReadFor)>,
    /// Copies waiting for the daemon's `SelectionText` (at most [`MAX_DESK_CHORES`]).
    copies: Vec<(u64, Board)>,
    /// The last token: unique in this process.
    last: u64,
    /// When the oldest clip is a day old (`docs/09` §5): one wake-up then, none without clips.
    pub(crate) sweep_at: Option<Instant>,
    /// The paths dropped in this turn of the event loop, and where the first one was dropped.
    drops: Vec<PathBuf>,
    drop_at: Option<ferrum_ui::Point>,
}

impl Clip {
    /// One path of a drop.
    pub(super) fn drop_path(&mut self, path: PathBuf, at: Option<ferrum_ui::Point>) {
        if self.drops.is_empty() {
            self.drop_at = at;
        }
        self.drops.push(path);
    }

    /// The paths dropped in this turn and where, if any.
    pub(super) fn take_drops(&mut self) -> Option<(Vec<PathBuf>, Option<ferrum_ui::Point>)> {
        (!self.drops.is_empty()).then(|| (std::mem::take(&mut self.drops), self.drop_at.take()))
    }

    fn next(&mut self) -> u64 {
        self.last = self.last.wrapping_add(1);
        self.last
    }
}

impl App {
    /// Runs a WP-11 action; the others come back.
    pub(super) fn clipboard_action(&mut self, action: Action) -> Option<Action> {
        match action {
            Action::Select { session, action } => {
                self.send(&ClientMessage::Select { session_id: session, action });
            }
            Action::CopySelection { session, board } => self.copy(session, board),
            Action::Paste { session, board } => self.read(board, ReadFor::Paste(session)),
            Action::AnswerClipboardRead { session, board } => {
                self.read(board, ReadFor::Answer(session));
            }
            Action::WriteClipboard { board, text } => {
                self.ipc.desk(DeskChore::Write { board: board_of(board), text });
            }
            Action::DropOnPane { session, paths } => self.drop_on(session, &paths),
            Action::OpenLink { session, link } => self.open_link(session, &link),
            Action::AutoScroll(delay) => self.pending.auto_scroll_at = Some(Instant::now() + delay),
            other => return Some(other),
        }
        None
    }

    /// Asks the daemon for the text of `session`'s selection (protocol 1.4).
    fn copy(&mut self, session: SessionId, board: ClipboardTarget) {
        if self.protocol_minor.is_none_or(|minor| minor < CLIPBOARD_MINOR) {
            return tracing::debug!("the daemon is older than the selection messages");
        }
        if self.clip.copies.len() >= MAX_DESK_CHORES {
            return tracing::warn!("the daemon has not answered the earlier copies");
        }
        let request = self.clip.next();
        self.clip.copies.push((request, board_of(board)));
        self.send(&ClientMessage::CopySelection { session_id: session, request });
    }

    fn read(&mut self, board: ClipboardTarget, purpose: ReadFor) {
        if self.clip.reads.len() >= MAX_DESK_CHORES {
            return tracing::warn!("the clipboard has not answered the earlier reads");
        }
        let token = self.clip.next();
        self.clip.reads.push((token, purpose));
        // Only a paste of the clipboard may paste an image (`FR-UI-011`).
        let images = matches!(purpose, ReadFor::Paste(_))
            && board == ClipboardTarget::Clipboard
            && self.settings.terminal.paste_images;
        let clips = images.then(|| self.clips_dir.clone());
        self.ipc.desk(DeskChore::Read { token, board: board_of(board), clips });
    }

    /// A daemon message of WP-11: a copy's text, or a program's OSC 52 request.
    pub(super) fn clipboard_message(&mut self, message: &DaemonMessage) {
        match message {
            DaemonMessage::SelectionText { request, text, is_truncated } => {
                let Some(at) = self.clip.copies.iter().position(|(r, _)| r == request) else {
                    return;
                };
                let (_, board) = self.clip.copies.remove(at);
                if text.as_str().is_empty() {
                    return; // the selection ended meanwhile: the clipboard keeps what it had
                }
                self.ipc.desk(DeskChore::Write { board, text: text.as_str().to_owned() });
                if *is_truncated {
                    self.notify(&ferrum_ui::Notice::CopyTruncated);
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

    /// The IPC thread read a clipboard for request `token`.
    pub(super) fn pasted(&mut self, token: u64, pasted: Pasted, next_sweep: Option<SystemTime>) {
        self.sweep_after(next_sweep);
        let Some(at) = self.clip.reads.iter().position(|(t, _)| *t == token) else { return };
        let (_, purpose) = self.clip.reads.remove(at);
        let text = match pasted {
            Pasted::Text(text) if text.is_empty() => return, // nothing to paste
            Pasted::Text(text) => text,
            Pasted::Image(path) => {
                let session = match purpose {
                    ReadFor::Paste(session) | ReadFor::Answer(session) => session,
                };
                let Some(text) = quoted(self.shell_of(session), &[path]) else {
                    return self.notify(&ferrum_ui::Notice::PathNotText);
                };
                text
            }
            Pasted::Nothing => return,
            Pasted::Failed => return self.notify(&ferrum_ui::Notice::ClipboardFailed),
        };
        match purpose {
            ReadFor::Paste(session) => {
                if let Some(window) = &mut self.window {
                    window.view.paste(session, &text, &mut self.actions);
                }
            }
            ReadFor::Answer(session) => {
                self.send(&ClientMessage::ClipboardReply {
                    session_id: session,
                    text: Text::new(text),
                });
            }
        }
    }

    /// Dropped paths, quoted for `session`'s shell and separated by spaces, pasted into it.
    fn drop_on(&mut self, session: SessionId, paths: &[PathBuf]) {
        let Some(text) = quoted(self.shell_of(session), paths) else {
            return self.notify(&ferrum_ui::Notice::PathNotText);
        };
        if let Some(window) = &mut self.window {
            window.view.paste(session, &text, &mut self.actions);
        }
    }

    /// The shell of `session`: its profile's program, else the default profile's, else the
    /// login shell (`FR-SESS-004`).
    pub(super) fn shell_of(&self, session: SessionId) -> ShellKind {
        let shells = &self.settings.shells;
        let name = self.state.profile_of(session).or(shells.default_profile.as_deref());
        let profile = name.and_then(|name| shells.profiles.iter().find(|p| p.name == name));
        ShellKind::of_program(profile.map_or(self.default_shell.as_str(), |p| p.command.as_str()))
    }

    /// The next clip sweep is due at `next` (one wake-up, `docs/09` §5).
    fn sweep_after(&mut self, next: Option<SystemTime>) {
        if let Some(next) = next {
            let left = next.duration_since(SystemTime::now()).unwrap_or_default();
            self.clip.sweep_at = Some(Instant::now() + left);
        }
    }

    /// The clips sweep is due: the IPC thread removes the old clips.
    pub(super) fn sweep_clips(&mut self) {
        self.clip.sweep_at = None;
        self.ipc.desk(DeskChore::Sweep(self.clips_dir.clone()));
    }

    /// The sweep ran: the next one, if a clip is left.
    pub(super) fn clips_swept(&mut self, next: Option<SystemTime>) {
        self.sweep_after(next);
    }

    fn notify(&mut self, notice: &ferrum_ui::Notice) {
        if let Some(window) = &mut self.window {
            window.view.notify(notice);
            window.window.request_redraw();
        }
    }

    /// The clipboard could not be written.
    pub(super) fn clipboard_failed(&mut self) {
        self.notify(&ferrum_ui::Notice::ClipboardFailed);
    }

    /// The connection ended: copies waiting for the daemon get no answer.
    pub(super) fn clipboard_disconnected(&mut self) {
        self.clip.copies.clear();
    }
}

/// `paths` quoted for `shell` and separated by spaces; `None` when one is not valid text, which
/// is refused rather than changed (`docs/11` §4: never a lossy string).
fn quoted(shell: ShellKind, paths: &[PathBuf]) -> Option<String> {
    let texts: Option<Vec<&str>> = paths.iter().map(|path| path.to_str()).collect();
    Some(quote_paths(shell, texts?))
}

fn board_of(target: ClipboardTarget) -> Board {
    match target {
        ClipboardTarget::Primary => Board::Primary,
        _ => Board::Clipboard,
    }
}

mod links;

#[cfg(test)]
mod tests {
    use super::*;

    /// B-2, `docs/11` §4: a path that is not valid text is refused, never pasted changed.
    #[test]
    fn a_path_that_is_not_text_is_refused_not_changed() {
        let good = [PathBuf::from("/tmp/a b"), PathBuf::from("/tmp/c")];
        assert_eq!(quoted(ShellKind::Posix, &good).as_deref(), Some("'/tmp/a b' '/tmp/c'"));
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
        assert_eq!(quoted(ShellKind::Posix, &[good[0].clone(), bad]), None);
    }
}
