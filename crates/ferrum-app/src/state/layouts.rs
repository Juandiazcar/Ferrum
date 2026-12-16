//! The projects' layouts as the daemon announced them (`FR-PROJ-005`; `docs/02` §4: the daemon
//! is authoritative): from each project's state after `Welcome` and every `LayoutEvent`, checked
//! against the project's sessions.
//!
//! A layout the window stores is shown at once and remembered as in flight until the daemon
//! answers it (the daemon answers every `SaveLayout`: with the layout stored, or with the one it
//! keeps when it refuses it). While newer saves are in flight, the echo of an older one is not
//! shown, so the window never steps back; an answer that matches no save in flight (a refusal, or
//! another client's change) is the daemon's layout and replaces whatever the window had.

use std::collections::HashSet;

use ferrum_project::{Layout, SessionKey};
use ferrum_proto::ProjectId;

use super::ClientState;

/// Most saves remembered in flight per project. A daemon answers each one within a frame; a
/// daemon older than WP-10 does not answer a refused one, so the oldest is forgotten past this
/// (a person's edits never come this fast).
pub(crate) const MAX_SAVES_IN_FLIGHT: usize = 64;

impl ClientState {
    /// Takes `wire`, announced by the daemon, as `project`'s layout (an empty one clears it, an
    /// invalid one is ignored); the echo of a save older than one still in flight is skipped.
    pub(crate) fn set_wire_layout(&mut self, project: ProjectId, wire: &ferrum_proto::Layout) {
        let known: HashSet<SessionKey> =
            self.sessions_of(project).iter().map(|id| SessionKey(id.0)).collect();
        let Ok(layout) = ferrum_daemon::layout::from_proto(wire, &known) else {
            return tracing::warn!("the daemon announced a layout that is not a valid tree");
        };
        if let Some(saves) = self.saving.get_mut(&project) {
            match saves.iter().position(|saved| Some(saved) == layout.as_ref()) {
                Some(at) => {
                    saves.drain(..=at);
                    if !saves.is_empty() {
                        return; // a newer save is in flight: its echo follows
                    }
                }
                None => saves.clear(), // the daemon's own layout: it wins
            }
        }
        self.set_layout(project, layout);
    }

    /// The window stores `layout` as `project`'s: shown at once, in flight until answered.
    pub(crate) fn save_layout(&mut self, project: ProjectId, layout: Layout) {
        let saves = self.saving.entry(project).or_default();
        if saves.len() >= MAX_SAVES_IN_FLIGHT {
            saves.pop_front();
        }
        saves.push_back(layout.clone());
        self.set_layout(project, Some(layout));
    }

    /// `project`'s layout, if it has one.
    pub(crate) fn layout_of(&self, project: ProjectId) -> Option<&Layout> {
        self.layouts.get(&project)
    }

    /// Sets (or with `None` clears) `project`'s layout.
    fn set_layout(&mut self, project: ProjectId, layout: Option<Layout>) {
        match layout {
            Some(layout) => {
                self.layouts.insert(project, layout);
            }
            None => {
                self.layouts.remove(&project);
            }
        }
    }
}
