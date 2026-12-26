//! The user's limits of a project (`projects.limits`, `FR-PROJ-001`): what the daemon would refuse
//! without an answer is said here and not asked for, and what it refused is told.

use ferrum_config::ProjectLimits;
use ferrum_proto::{ProjectId, SessionId};
use ferrum_ui::{Notice, known_limits};

use crate::app::App;

/// What a request starts, to see that the daemon started nothing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(in crate::app) enum Starts {
    /// A session, unless this project has one by then.
    In(ProjectId),
    /// A session.
    One,
    /// A project more than this many.
    Copy(usize),
}

impl App {
    /// A new id for a request that starts something; when nothing starts the user is told.
    pub(super) fn starting(&mut self, starts: Starts) -> u64 {
        let request = self.request();
        self.pending.starts = Some((request, starts));
        request
    }

    /// The daemon answered `request` with `session`: when nothing started, the user is told.
    pub(super) fn tell_nothing_started(&mut self, request: u64, session: Option<SessionId>) {
        if let Some((_, starts)) = self.pending.starts.take_if(|(id, _)| *id == request)
            && session.is_none()
            && match starts {
                Starts::In(project) => {
                    self.state.has_project(project) && self.state.sessions_of(project).is_empty()
                }
                Starts::One => true,
                Starts::Copy(before) => self.state.project_ids().count() <= before,
            }
        {
            self.notify(&Notice::NothingStarted);
        }
    }

    /// The limits the daemon holds projects to, as far as this app knows.
    pub(super) fn limits(&self) -> ProjectLimits {
        known_limits(self.settings.projects.limits, self.protocol_minor.unwrap_or_default())
    }

    /// Whether `project` has as many sessions as it may, which the user is told: the daemon has no
    /// answer for a session it does not start.
    pub(in crate::app) fn refuse_session(&mut self, project: ProjectId) -> bool {
        let most = self.limits().max_sessions.get();
        let is_full = self.state.sessions_of(project).len() >= usize::from(most);
        if is_full {
            self.notify(&Notice::NoRoomForSession(most));
        }
        is_full
    }
}
