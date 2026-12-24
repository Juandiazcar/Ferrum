//! Requests about what a client shows and types: attach, detach, input, resize and scroll
//! (`docs/02` §4); searches and prompts are in `find` and `listing`. Mutations of
//! sessions and projects are in `mutations`, held to the client's rate limit (`docs/10` §2).

use std::sync::atomic::Ordering;

use ferrum_proto::{
    CLIPBOARD_MINOR, ClientMessage, DaemonMessage, HISTORY_WINDOW_MINOR, SessionId, Viewport,
};
use ferrum_vt::Size;

use super::Daemon;
use crate::client::Phase;
use crate::frame::HistoryReply;
use crate::session::writer::InputRefused;
use crate::view::View;

impl Daemon {
    /// Handles one request of an accepted client.
    pub(super) fn handle_request(&mut self, client: u64, message: ClientMessage) {
        match message {
            ClientMessage::Attach { session_id, viewport, want_scrollback_rows } => {
                self.attach(client, session_id, viewport, want_scrollback_rows);
            }
            ClientMessage::Detach { session_id } => self.detach(client, session_id),
            ClientMessage::Input { session_id, bytes } => {
                self.input(session_id, bytes.as_slice());
            }
            ClientMessage::Resize { session_id, viewport } => self.resize(session_id, viewport),
            ClientMessage::Scroll { session_id, offset } => self.scroll(client, session_id, offset),
            ClientMessage::Search { .. }
            | ClientMessage::Find { .. }
            | ClientMessage::ListPrompts { .. }
            | ClientMessage::RefreshCwd { .. } => self.handle_search(client, message),
            ClientMessage::CellSize { .. } | ClientMessage::GetImage { .. } => {
                self.handle_images(client, &message);
            }
            // Its rows may have scrolled since the client saw them: 1.4 selects by stable line.
            ClientMessage::Select { .. } => {}
            ClientMessage::SelectStable { .. }
            | ClientMessage::CopySelection { .. }
            | ClientMessage::ClipboardReply { .. } => self.handle_clipboard(client, message),
            ClientMessage::Hello(_) => {
                tracing::warn!("a client sent a second hello; it is disconnected");
                if let Some(c) = self.clients.get_mut(&client) {
                    c.phase = Phase::Closing;
                }
            }
            ClientMessage::ReloadSettings => self.reload_settings(client),
            ClientMessage::GetRecipe { project_id } => self.recipe_reply(client, project_id),
            ClientMessage::StageProjects { .. } | ClientMessage::ImportProjects { .. } => {
                self.handle_transfer(client, &message);
            }
            other => self.limited_mutation(client, other),
        }
    }

    /// The requests about a selection, of protocol 1.4: a client that negotiated less does not know
    /// their answers.
    fn handle_clipboard(&mut self, client: u64, message: ClientMessage) {
        if !self.clients.get(&client).is_some_and(|c| c.speaks(CLIPBOARD_MINOR)) {
            return;
        }
        match message {
            ClientMessage::SelectStable { session_id, action } => {
                self.select(client, session_id, action);
            }
            ClientMessage::CopySelection { session_id, request } => {
                self.copy_selection(client, session_id, request);
            }
            ClientMessage::ClipboardReply { session_id, request, text } => {
                self.clipboard_reply(session_id, request, text);
            }
            _ => {}
        }
    }

    /// A mutation, unless the client exceeded its rate, the worker's backlog is full or an import
    /// replaces the projects.
    fn limited_mutation(&mut self, client: u64, message: ClientMessage) {
        let now = self.ports.clock.now();
        let Some(c) = self.clients.get_mut(&client) else { return };
        if !c.allow_mutation(now) || self.is_backlog_full() || self.transfer.is_importing() {
            tracing::warn!("a request sent too fast or during an import was dropped");
            // A dropped request is still answered, so the client stops waiting for it. It caused
            // nothing the answer has to follow, so that takes no job: the queue stays bounded.
            if let Some(request) = request_of(&message) {
                self.replies.push((client, DaemonMessage::Answered { request, session: None }));
            }
            // So is a dropped layout: the window goes back to the stored one.
            if let ClientMessage::SaveLayout { project_id, .. } = message {
                self.layout_reply(client, project_id);
            } else if let ClientMessage::SetRecipe { project_id, .. } = message {
                self.recipe_reply(client, project_id);
            }
            return;
        }
        self.handle_mutation(client, message);
    }

    fn attach(&mut self, client: u64, id: SessionId, viewport: Viewport, history: u16) {
        let Some(session) = self.sessions.get_mut(&id) else { return };
        session.activity_sent = false;
        let Some(c) = self.clients.get_mut(&client) else { return };
        c.views.insert(id, View::attached(history));
        self.resize(id, viewport);
        self.schedule_frame(id);
        self.refresh_cwd(id);
    }

    fn detach(&mut self, client: u64, id: SessionId) {
        if let Some(c) = self.clients.get_mut(&client) {
            c.views.remove(&id);
            c.listings.forget(id);
        }
        self.end_search(client, id);
    }

    /// Writes input to the session's child; its echo is paced like any output.
    pub(super) fn input(&mut self, id: SessionId, bytes: &[u8]) {
        let Some(session) = self.sessions.get_mut(&id) else { return };
        let Some(input) = session.pty.as_mut().and_then(|p| p.input.as_mut()) else {
            return; // the session exited: input goes nowhere
        };
        if input.send(bytes) == Err(InputRefused::Full) {
            tracing::warn!(session = id.0, "input dropped: the program is not reading it");
        }
        self.watch_input(id);
    }

    /// Records a new size; it is applied when the terminal is here (`dispatch_resizes`). A
    /// reflow still running for an older size stops at its next chunk boundary.
    fn resize(&mut self, id: SessionId, viewport: Viewport) {
        let Some(session) = self.sessions.get_mut(&id) else { return };
        let size = Size::new(viewport.cols, viewport.rows);
        session.size = size;
        let current = session.term.as_deref().map(ferrum_vt::Terminal::size);
        if current != Some(size) || session.pending_size.is_some() {
            session.pending_size = Some(size);
            session.reflow_cancel.store(true, Ordering::Release);
            self.end_selections(id); // a reflow renumbers the lines
        }
    }

    /// The rows above history row `offset` for one screen, as `HistoryWindow` for clients at
    /// protocol 1.2 and later (answered even past the end) and as `Rows` before.
    fn scroll(&mut self, client: u64, id: SessionId, offset: u32) {
        let Some(c) = self.clients.get_mut(&client) else { return };
        let window = c.version().is_some_and(|version| version.minor >= HISTORY_WINDOW_MINOR);
        let Some(view) = c.views.get_mut(&id) else { return };
        view.history_form = if window { HistoryReply::Window } else { HistoryReply::Rows };
        let rows =
            self.sessions.get(&id).and_then(|s| s.term.as_deref()).map_or(0, |t| t.grid().lines());
        let rows = u32::try_from(rows).unwrap_or(u32::MAX);
        view.history = Some(offset.saturating_sub(rows)..offset);
        self.schedule_frame(id);
    }
}

/// The session a request is about: a panic in the request fails it.
pub(super) fn session_of(message: &ClientMessage) -> Option<SessionId> {
    match message {
        ClientMessage::Attach { session_id, .. }
        | ClientMessage::Detach { session_id }
        | ClientMessage::Input { session_id, .. }
        | ClientMessage::Resize { session_id, .. }
        | ClientMessage::Scroll { session_id, .. }
        | ClientMessage::Search { session_id, .. }
        | ClientMessage::Find { session_id, .. }
        | ClientMessage::ListPrompts { session_id, .. }
        | ClientMessage::RefreshCwd { session_id }
        | ClientMessage::GetImage { session_id, .. }
        | ClientMessage::SelectStable { session_id, .. }
        | ClientMessage::CopySelection { session_id, .. }
        | ClientMessage::ClipboardReply { session_id, .. }
        | ClientMessage::CloseSession { session_id }
        | ClientMessage::Restart { session_id }
        | ClientMessage::RenameSession { session_id, .. }
        | ClientMessage::MoveSession { session_id, .. } => Some(*session_id),
        _ => None,
    }
}

/// The request number of a 1.3 request that is answered with `Answered`.
fn request_of(message: &ClientMessage) -> Option<u64> {
    match message {
        ClientMessage::NewProject(spec) => Some(spec.request),
        ClientMessage::OpenProject { request, .. }
        | ClientMessage::QuickTerminal { request, .. }
        | ClientMessage::DuplicateLayout { request, .. } => Some(*request),
        _ => None,
    }
}
