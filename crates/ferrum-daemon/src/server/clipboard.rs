//! The selection and the clipboard (protocol 1.4, WP-11): a client's `Select` sets its selection
//! of a session (`crate::selection`), `CopySelection` asks for its text, and OSC 52 requests go
//! to the clients, whose policy decides (`docs/10` §3 item 4); a read the user allowed comes back
//! as `ClipboardReply`.

use ferrum_proto::{
    CLIPBOARD_MINOR, ClipboardRequest, DaemonMessage, SelectAction, SelectionKind, SessionId, Text,
};
use ferrum_vt::Copied;

use super::Daemon;
use crate::client::{Client, Whole};
use crate::encode::Term;
use crate::selection::Selected;
use crate::session::sink::ClipboardEvent;
use crate::view::View;
use crate::worker::{CopyJob, Job};

impl Daemon {
    /// A client changes its selection of session `id`; the cells to paint follow the next frame.
    pub(super) fn select(&mut self, client: u64, id: SessionId, action: SelectAction) {
        let word_chars = &self.config.settings.terminal.word_characters;
        let Some(term) = self.sessions.get(&id).and_then(|s| s.term.as_deref()) else {
            return; // lent to a reflow, which ends every selection anyway
        };
        let Some(view) = self.clients.get_mut(&client).and_then(|c| c.views.get_mut(&id)) else {
            return;
        };
        // The points are in the coordinates of the last frame this client got (A-05).
        let seen = (term, view.screen_top.unwrap_or_else(|| term.screen_line(0)));
        match action {
            SelectAction::Start { point, kind } => {
                view.selection = Some(Selected::start(seen, point, kind, word_chars));
            }
            SelectAction::Extend(point) => {
                if let Some(selected) = &mut view.selection {
                    selected.extend(seen, point, word_chars);
                } else {
                    let kind = SelectionKind::Simple;
                    view.selection = Some(Selected::start(seen, point, kind, word_chars));
                }
            }
            _ => view.selection = None,
        }
        self.schedule_frame(id);
    }

    /// Answers `CopySelection` with the text of the client's selection (empty without one). The
    /// text is read on the worker from a copy source taken now (`docs/02` §5, A-04).
    pub(super) fn copy_selection(&mut self, client: u64, id: SessionId, request: u64) {
        let term = self.sessions.get(&id).and_then(|s| s.term.as_deref());
        let Some(c) = self.clients.get(&client) else { return };
        if c.version().is_none_or(|version| version.minor < CLIPBOARD_MINOR) {
            return;
        }
        let selected = c.views.get(&id).and_then(|view| view.selection);
        let job = term.and_then(|term| {
            let selection = selected?.current(term).copied()?;
            let source = crate::session::guarded(|| term.copy_source())?;
            Some(CopyJob { client, request, source, selection })
        });
        match job {
            Some(job) => self.submit(Job::Copy(Box::new(job))),
            None => self.send_copy(client, request, None),
        }
    }

    /// Sends a copy's text whole to the client that asked (A-03: never at the cost of its
    /// connection).
    pub(super) fn send_copy(&mut self, client: u64, request: u64, copied: Option<Copied>) {
        let Some(c) = self.clients.get_mut(&client) else { return };
        let (text, is_truncated) =
            copied.map_or((String::new(), false), |c| (c.text, c.is_truncated));
        let message = DaemonMessage::SelectionText { request, text: Text::new(text), is_truncated };
        c.send_whole(&message, Whole::Copy);
    }

    /// Ends every selection of session `id` (its lines were renumbered by a resize).
    pub(super) fn clear_selections(&mut self, id: SessionId) {
        for client in self.clients.values_mut() {
            if let Some(view) = client.views.get_mut(&id) {
                view.selection = None;
            }
        }
    }

    /// A program's OSC 52 request goes to the clients; a read waits for its answer.
    pub(super) fn report_clipboard(&mut self, id: SessionId, event: ClipboardEvent) {
        let request = match event {
            ClipboardEvent::Store { target, bytes } => {
                let Ok(text) = String::from_utf8(bytes) else {
                    tracing::debug!(
                        session = id.0,
                        "an OSC 52 write that is not UTF-8 was dropped"
                    );
                    return;
                };
                ClipboardRequest::Store { target, text: Text::new(text) }
            }
            ClipboardEvent::Load { target, selection } => {
                if let Some(session) = self.sessions.get_mut(&id) {
                    session.pending_read = Some(selection);
                }
                ClipboardRequest::Load { target }
            }
        };
        // Whole to each 1.4 client: a 1 MB write must not cost a client its connection (A-03).
        let message = DaemonMessage::Clipboard { session_id: id, request };
        for client in self.clients.values_mut() {
            if client.version().is_some_and(|version| version.minor >= CLIPBOARD_MINOR) {
                client.send_whole(&message, Whole::Clipboard);
            }
        }
    }

    /// The user allowed a program's clipboard read: the session's pending read is answered.
    pub(super) fn clipboard_reply(&mut self, id: SessionId, text: &Text) {
        let Some(session) = self.sessions.get_mut(&id) else { return };
        let Some(term) = session.term.as_deref_mut() else { return };
        let Some(selection) = session.pending_read.take() else {
            tracing::debug!(session = id.0, "a clipboard reply with no read waiting was dropped");
            return;
        };
        // The answer is up to 1 MB of base64 (A-02): past the cap on query replies, into the
        // session's input queue.
        term.sink_mut().set_answering(true);
        term.answer_clipboard_request(&selection, text.as_str().as_bytes());
        term.sink_mut().set_answering(false);
        self.after_output(id); // writes the reply to the program
    }
}

/// Sends `view`'s selection when it differs from what the client has (protocol 1.4).
pub(super) fn send_selection(client: &mut Client, term: &Term, id: SessionId, view: &mut View) {
    if client.version().is_none_or(|version| version.minor < CLIPBOARD_MINOR) {
        return;
    }
    let span = view.selection.and_then(|selected| selected.span(term));
    if span.is_none() {
        view.selection = None; // ended with its screen
    }
    if span != view.sent_selection {
        view.sent_selection = span;
        client.send(&DaemonMessage::Selection { session_id: id, span });
    }
}
