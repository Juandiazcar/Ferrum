//! What clients are told: the whole state after `Welcome` (`ProjectEvent::Created` per project,
//! `SessionEvent::Created` per session, the files set aside at start, then `Synced`;
//! FR-SESS-002) and every change as it happens. Session events go through the [`EventBus`]
//! (`docs/02` §9) and reach the clients at the end of the turn, or before the next project event
//! (clients see changes in the order they were made); a session's events wait until its `Created`
//! went out. A message newer than a client's negotiated minor version is replaced
//! by its 1.0 form, or left out when it has none (`docs/02` §4: additive changes only).
//!
//! [`EventBus`]: crate::EventBus

use std::path::PathBuf;

use ferrum_project::Project;
use ferrum_proto::{
    CLIPBOARD_MINOR, DaemonMessage, List, PROGRAM_MINOR, PROJECTS_MINOR, ProjectChange,
    ProjectEvent, ProjectId, ProjectInfo, ProtocolVersion, Rgb, SEARCH_MINOR, SESSION_STATE_MINOR,
    SETTINGS_MINOR, SessionEvent, SessionId, SessionInfo, SessionStatus, TRANSFER_MINOR, Text,
};

use super::Daemon;
use crate::layout;
use crate::projects::Projects;
use crate::session::{Session, StartFailure};

/// The minor version that added `Failed`, `SpillDisabled`, `FileSetAside` and `SearchResults`.
pub(super) const MINOR_WITH_FAILED: u16 = 1;

impl Daemon {
    /// Publishes a session event on the bus once clients know the session; before its
    /// `Created` went out the event is held (`Session::hold`) and published right after it.
    pub(super) fn publish(&mut self, session_id: SessionId, event: SessionEvent) {
        let Some(session) = self.sessions.get_mut(&session_id) else { return };
        if session.announced {
            self.bus.publish(session_id, event);
        } else {
            session.hold(event);
        }
    }

    /// Delivers the events of this turn to the bus's subscribers and to every accepted client.
    /// Once a session's `Created` is delivered, the state sent to new clients lists it.
    pub(super) fn deliver_events(&mut self) {
        let clients = &mut self.clients;
        let sessions = &mut self.sessions;
        self.bus.deliver(|session_id, event| {
            if let SessionEvent::Created(_) = event
                && let Some(session) = sessions.get_mut(&session_id)
            {
                session.created_queued = false;
            }
            for client in clients.values_mut() {
                let Some(version) = client.version() else { continue };
                if let Some(event) = downgrade_event(event, version) {
                    client.send(&DaemonMessage::SessionEvent { session_id, event });
                }
            }
        });
    }

    /// Sends each reply to its client, if it is still connected and understands it.
    pub(super) fn deliver_replies(&mut self) {
        for (client, message) in std::mem::take(&mut self.replies) {
            let Some(c) = self.clients.get_mut(&client) else { continue };
            let Some(version) = c.version() else { continue };
            if let Some(message) = downgrade(&message, version) {
                c.send(&message);
            }
        }
    }

    /// Sends a message to every accepted client, in the form its version understands.
    pub(super) fn broadcast(&mut self, message: &DaemonMessage) {
        for client in self.clients.values_mut() {
            let Some(version) = client.version() else { continue };
            if let Some(message) = downgrade(message, version) {
                client.send(&message);
            }
        }
    }

    /// Broadcasts `message` once the project writes queued before it are on disk, so a client
    /// never learns of a change a crash could still lose (`docs/02` §4: authoritative in D).
    pub(super) fn announce(&mut self, message: DaemonMessage) {
        self.submit(crate::worker::Job::Announce(Box::new(message)));
    }

    /// An announcement whose writes are on disk. Session events go on the bus; a session's
    /// `Created` is rebuilt now, so it carries the current title and status, and opens the
    /// session's other events.
    pub(super) fn announced(&mut self, message: DaemonMessage) {
        let DaemonMessage::SessionEvent { session_id, event } = message else {
            // The session events announced before it wait on the bus: they go out first.
            self.deliver_events();
            return self.broadcast(&message);
        };
        if !matches!(event, SessionEvent::Created(_)) {
            return self.bus.publish(session_id, event);
        }
        let Some(info) = self.session_info(session_id) else { return };
        let Some(session) = self.sessions.get_mut(&session_id) else { return };
        session.announced = true;
        // Until the bus delivers it, `send_state` leaves the session out (no second `Created`).
        session.created_queued = true;
        let held = std::mem::take(&mut session.held);
        let started = self.start_events(session_id);
        self.bus.publish(session_id, SessionEvent::Created(info));
        for event in started.chain(held) {
            self.bus.publish(session_id, event);
        }
    }

    /// What a session runs and how that started, to tell after its `Created`.
    fn start_events(&self, id: SessionId) -> impl Iterator<Item = SessionEvent> + use<> {
        let program = self.sessions.get(&id).map(|s| SessionEvent::Program(s.program.clone()));
        program.into_iter().chain(self.started_event(id))
    }

    /// How a session's process started: `SessionEvent::Started` with its pid, start and profile,
    /// also once it is over, or `StartFailed`.
    fn started_event(&self, id: SessionId) -> Option<SessionEvent> {
        let session = self.sessions.get(&id)?;
        let profile = Some(session.profile.clone());
        if let Some(StartFailure { reason, command }) = session.start_failure.clone() {
            return Some(SessionEvent::StartFailed { reason, command, profile });
        }
        let (pid, started_at) = session.started?;
        Some(SessionEvent::Started { pid, started_at, profile })
    }

    /// The listing of a session.
    pub(super) fn session_info(&self, id: SessionId) -> Option<SessionInfo> {
        let session = self.sessions.get(&id)?;
        let project = self.projects.get(ferrum_project::ProjectId(session.project.0));
        let entry = project.and_then(|p| p.sessions().iter().find(|entry| entry.key.0 == id.0));
        let title = session.term.as_deref().map_or("", |term| term.title());
        Some(SessionInfo {
            project_id: session.project,
            kind: session.kind.to_proto(),
            name: entry.and_then(|entry| entry.name.as_deref()).map(Text::new),
            title: Text::new(title),
            status: session.status.clone(),
        })
    }

    /// Tells a newly accepted client the whole state.
    pub(super) fn send_state(&mut self, client_id: u64) {
        let mut messages: Vec<DaemonMessage> = self
            .projects
            .ordered()
            .map(|project| {
                DaemonMessage::ProjectEvent(ProjectEvent::Created(project_info(project)))
            })
            .collect();
        // A window of before 1.10 takes a `Started` for a process that still runs.
        let is_new = self.clients.get(&client_id).is_some_and(|c| c.speaks(PROGRAM_MINOR));
        for (&id, session) in &self.sessions {
            let is_told = |event: &SessionEvent| {
                is_new || session.pty.is_some() || !matches!(event, SessionEvent::Started { .. })
            };
            if session.announced
                && !session.created_queued
                && let Some(info) = self.session_info(id)
            {
                let event = SessionEvent::Created(info);
                messages.push(DaemonMessage::SessionEvent { session_id: id, event });
                let cwd = session.cwd.uri.clone().map(SessionEvent::CwdChanged);
                let busy = session.is_busy.then_some(SessionEvent::Command { is_running: true });
                let progress = session.progress;
                let progress =
                    progress.map(|(state, value)| SessionEvent::Progress { state, value });
                let work = busy.into_iter().chain(progress);
                let spill = session.is_spill_untold.then_some(SessionEvent::SpillDisabled);
                let state = self.start_events(id).filter(is_told).chain(cwd).chain(work);
                for event in state.chain(spill) {
                    messages.push(DaemonMessage::SessionEvent { session_id: id, event });
                }
            }
        }
        messages.extend(self.set_aside.iter().cloned());
        messages.push(DaemonMessage::Synced);
        let Some(client) = self.clients.get_mut(&client_id) else { return };
        let Some(version) = client.version() else { return };
        for message in &messages {
            if let Some(message) = downgrade(message, version) {
                client.send(&message);
            }
        }
        if version.minor >= MINOR_WITH_FAILED {
            let told = |session: &&mut Session| session.announced && !session.created_queued;
            for session in self.sessions.values_mut().filter(told) {
                session.is_spill_untold = false;
            }
        }
    }
}

/// The protocol form of a project.
pub(super) fn project_info(project: &Project) -> ProjectInfo {
    let roots = project.roots().iter().map(|root| Text::new(root.to_string_lossy())).collect();
    let sessions = project.sessions().iter().map(|entry| SessionId(entry.key.0)).collect();
    let color = project.color();
    // Projects are held to the limits (at most 64 roots and 1 024 sessions), below the list cap.
    ProjectInfo {
        project_id: ProjectId(project.id().0),
        name: Text::new(project.name()),
        color: Rgb { r: color.r, g: color.g, b: color.b },
        icon: project.icon().map(Text::new),
        roots: List::new(roots).unwrap_or_default(),
        sessions: List::new(sessions).unwrap_or_default(),
        layout: layout::to_proto(project.layout()),
    }
}

/// The form of `event` a client at `version` understands; `None` when it has none.
fn downgrade_event(event: &SessionEvent, version: ProtocolVersion) -> Option<SessionEvent> {
    let needed = match event {
        SessionEvent::Started { .. } => PROJECTS_MINOR,
        SessionEvent::StartFailed { .. } | SessionEvent::Command { .. } => SESSION_STATE_MINOR,
        SessionEvent::Program(_) => PROGRAM_MINOR,
        _ => 0,
    };
    if version.minor < needed {
        return None;
    }
    if version.minor >= MINOR_WITH_FAILED {
        return Some(event.clone());
    }
    match event {
        SessionEvent::Failed { .. } => Some(SessionEvent::Killed),
        SessionEvent::SpillDisabled => None,
        SessionEvent::Created(info) if matches!(info.status, SessionStatus::Failed { .. }) => {
            let info = SessionInfo { status: SessionStatus::Killed, ..info.clone() };
            Some(SessionEvent::Created(info))
        }
        other => Some(other.clone()),
    }
}

fn downgrade(message: &DaemonMessage, version: ProtocolVersion) -> Option<DaemonMessage> {
    match message {
        DaemonMessage::SessionEvent { session_id, event } => {
            let event = downgrade_event(event, version)?;
            Some(DaemonMessage::SessionEvent { session_id: *session_id, event })
        }
        DaemonMessage::FileSetAside { .. } | DaemonMessage::SearchResults { .. }
            if version.minor < MINOR_WITH_FAILED =>
        {
            None
        }
        _ if version.minor < PROJECTS_MINOR && is_projects_message(message) => None,
        DaemonMessage::Selection { .. }
        | DaemonMessage::SelectionText { .. }
        | DaemonMessage::Clipboard { .. }
        | DaemonMessage::ScreenTop { .. }
            if version.minor < CLIPBOARD_MINOR =>
        {
            None
        }
        DaemonMessage::Matches { .. } | DaemonMessage::Prompts { .. }
            if version.minor < SEARCH_MINOR =>
        {
            None
        }
        DaemonMessage::Transferred { .. } if version.minor < TRANSFER_MINOR => None,
        DaemonMessage::Recipe { .. } if version.minor < SETTINGS_MINOR => None,
        other => Some(other.clone()),
    }
}

/// Whether `message` is one protocol 1.3 added (`PROJECTS_MINOR`), which no older client
/// decodes: it has no older form, so it is left out.
fn is_projects_message(message: &DaemonMessage) -> bool {
    matches!(
        message,
        DaemonMessage::Answered { .. }
            | DaemonMessage::ProjectEvent(
                ProjectEvent::Removed { .. }
                    | ProjectEvent::Updated { change: ProjectChange::SetRoots(_), .. }
            )
    )
}

/// `FileSetAside` for every file set aside at start: `config` ones and those of the projects
/// (`docs/02` §8 and §10).
pub(super) fn set_aside_messages(
    config: &[(PathBuf, PathBuf)],
    projects: &Projects,
) -> Vec<DaemonMessage> {
    let text = |path: &std::path::Path| Text::new(path.to_string_lossy());
    let files = config.iter().chain(&projects.set_aside);
    files
        .map(|(path, backup)| DaemonMessage::FileSetAside {
            path: text(path),
            backup: text(backup),
        })
        .collect()
}

#[cfg(test)]
mod tests;
