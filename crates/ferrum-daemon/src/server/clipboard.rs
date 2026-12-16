//! A program's OSC 52 requests (protocol 1.4, WP-11): they go to the clients, whose policy
//! decides (`docs/10` §3 item 4); a read the user allowed comes back as `ClipboardReply` with the
//! read's number, so an approval answers the read the user saw and no other.

use ferrum_proto::{
    CLIPBOARD_MINOR, ClipboardRequest, ClipboardTarget, DaemonMessage, SessionId, Text,
};

use super::Daemon;
use crate::client::Whole;
use crate::session::sink::Osc52;
use crate::session::{ClipboardAnswer, ClipboardRead, guarded};

/// What a session failed while its program's clipboard read was answered reports.
const FAILED_IN_ANSWER: &str = "internal error while answering a clipboard read";

impl Daemon {
    /// A program's OSC 52 requests go to the clients; a read waits for its answer.
    pub(super) fn report_clipboard(&mut self, id: SessionId, requests: Osc52) {
        let stores = [
            (ClipboardTarget::Clipboard, requests.writes.clipboard),
            (ClipboardTarget::Primary, requests.writes.primary),
        ];
        for (target, bytes) in stores {
            let Some(bytes) = bytes else { continue };
            let Ok(text) = String::from_utf8(bytes) else {
                tracing::debug!(session = id.0, "an OSC 52 write that is not UTF-8 was dropped");
                continue;
            };
            let request = ClipboardRequest::Store { target, text: Text::new(text) };
            self.send_clipboard(id, request, Whole::Store(id, target));
        }
        let reads = [
            (ClipboardTarget::Clipboard, requests.reads.clipboard),
            (ClipboardTarget::Primary, requests.reads.primary),
        ];
        for (target, selection) in reads {
            let Some(selection) = selection else { continue };
            self.last_read = self.last_read.wrapping_add(1);
            let request = self.last_read;
            if let Some(session) = self.sessions.get_mut(&id) {
                let read = ClipboardRead { request, selection };
                *session.pending_reads.slot(target) = Some(read);
            }
            let load = ClipboardRequest::Load { request, target };
            self.send_clipboard(id, load, Whole::Load(id, target));
        }
    }

    /// Sends `request` whole to each 1.4 client: a 1 MB write must not cost a client its
    /// connection (A-03). A client whose output is full misses it (logged by `send_whole`): the
    /// clipboard keeps what it had, and a read stays denied.
    fn send_clipboard(&mut self, id: SessionId, request: ClipboardRequest, kind: Whole) {
        let message = DaemonMessage::Clipboard { session_id: id, request };
        for client in self.clients.values_mut() {
            if client.speaks(CLIPBOARD_MINOR) {
                let _queued = client.send_whole(&message, kind);
            }
        }
    }

    /// The user allowed the read number `request` of the session's program.
    pub(super) fn clipboard_reply(&mut self, id: SessionId, request: u64, text: Text) {
        let Some(session) = self.sessions.get_mut(&id) else { return };
        let waiting = session.pending_reads.slots().into_iter();
        let answered = waiting
            .zip(session.pending_answers.slots())
            .find_map(|(read, answer)| Some((read.take_if(|r| r.request == request)?, answer)));
        let Some((read, answer)) = answered else {
            tracing::debug!(session = id.0, "a reply to no waiting clipboard read was dropped");
            return;
        };
        *answer = Some(ClipboardAnswer { selection: read.selection, text });
        self.answer_reads(id);
    }

    /// Writes the allowed answers to the program once the terminal is here (not lent to a reflow).
    pub(super) fn answer_reads(&mut self, id: SessionId) {
        while self.answer_read(id) {}
    }

    /// Writes one of them; false when none is left to write now.
    fn answer_read(&mut self, id: SessionId) -> bool {
        let Some(session) = self.sessions.get_mut(&id) else { return false };
        let Some(term) = session.term.as_deref_mut() else { return false };
        let waiting = session.pending_answers.slots().into_iter().find_map(Option::take);
        let Some(ClipboardAnswer { selection, text }) = waiting else { return false };
        // The answer is up to 1 MB of base64 (A-02): past the cap on query replies, into the
        // session's input queue.
        let answered = guarded(|| {
            term.sink_mut().begin_answer();
            term.answer_clipboard_request(&selection, text.as_str().as_bytes());
            term.sink_mut().end_answer();
        });
        if answered.is_none() {
            self.fail_session(id, FAILED_IN_ANSWER);
            return false;
        }
        self.after_output(id); // writes the reply to the program
        true
    }
}
