//! Where each session works: what its shell reports with `OSC 7` first; for a program that does
//! not, what the system says, asked when a client shows or focuses the session and when its
//! title changes, never on a timer (`docs/11` §2). It is announced to the clients
//! (`docs/09` §1, FR-PROJ-004) and remembered for the next start (FR-SESS-008).

use ferrum_project::SessionEntry;
use ferrum_proto::{SessionEvent, SessionId, Text};

use super::Daemon;
use crate::cwd;
use crate::worker::Job;

impl Daemon {
    /// The shell of session `id` reported `uri`. It does so at every prompt, and each report is
    /// announced: the branch may have changed (FR-PROJ-004). A report that names no directory of
    /// this machine is not: the session keeps the one it had.
    pub(super) fn shell_cwd(&mut self, id: SessionId, uri: &str) {
        let Some(session) = self.sessions.get_mut(&id) else { return };
        if cwd::from_uri(uri).is_none() {
            return;
        }
        session.cwd.is_from_shell = true;
        self.announce_cwd(id, uri);
    }

    /// Asks the system where the program of session `id` works, unless its shell reports it.
    pub(super) fn refresh_cwd(&mut self, id: SessionId) {
        self.isolate(id, |daemon| daemon.ask_cwd(id));
    }

    fn ask_cwd(&mut self, id: SessionId) {
        let Some(session) = self.sessions.get(&id).filter(|s| !s.cwd.is_from_shell) else {
            return;
        };
        let child = session.pty.as_ref().and_then(|pty| pty.child.as_deref());
        let Some(path) = child.and_then(ferrum_pty::PtyChild::foreground_cwd) else { return };
        let uri = cwd::to_uri(&path);
        if session.cwd.uri.as_ref().is_none_or(|known| known.as_str() != uri) {
            self.announce_cwd(id, &uri);
        }
    }

    fn announce_cwd(&mut self, id: SessionId, uri: &str) {
        self.remember_cwd(id, uri);
        let uri = Text::new(uri);
        if let Some(session) = self.sessions.get_mut(&id) {
            session.cwd.uri = Some(uri.clone());
        }
        self.publish(id, SessionEvent::CwdChanged(uri));
    }

    /// Remembers a session's working directory in its project (FR-SESS-008).
    pub(super) fn remember_cwd(&mut self, id: SessionId, uri: &str) {
        // A project file stores UTF-8 paths only: another cwd is not remembered (as before).
        let Some(path) = cwd::from_uri(uri).filter(|path| path.to_str().is_some()) else { return };
        let Some(project) = self.projects.owner_of(id.0) else { return };
        if self.projects.session_cwd(project, id.0) == Some(path.as_path()) {
            return; // shells report it at every prompt: write only changes
        }
        let changed = self.projects.update::<ferrum_project::ProjectError>(project, |parts| {
            if let Some(entry) =
                parts.sessions.iter_mut().find(|entry: &&mut SessionEntry| entry.key.0 == id.0)
            {
                entry.cwd = Some(path);
            }
            Ok(())
        });
        match changed {
            Ok(Some(write)) => self.submit(Job::Write(write)),
            Ok(None) => {}
            Err(_) => tracing::warn!(session = id.0, "a working directory was not remembered"),
        }
    }
}
