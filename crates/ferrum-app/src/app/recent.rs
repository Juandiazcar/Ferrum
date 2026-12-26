//! The projects the windows showed last (`docs/09` §8 *Projects*: "recent projects count"), the
//! newest first. The settings list them, bounded by `projects.recent_projects`; they are kept
//! with the window's state.

use ferrum_config::WindowState;
use ferrum_proto::{ProjectId, Uuid};
use ferrum_ui::edit::settings::SettingsNews;

use super::App;

/// See the module.
#[derive(Debug, Default)]
pub(super) struct Recent(Vec<ProjectId>);

impl Recent {
    /// The ones a former launch kept.
    pub(super) fn of(state: &WindowState) -> Self {
        let id = |text: &String| Uuid::parse_str(text).ok().map(ProjectId);
        Self(state.recent_projects.iter().filter_map(id).collect())
    }
}

impl App {
    pub(super) fn most_recent(&self) -> usize {
        usize::from(self.settings.projects.recent_projects.get())
    }

    /// The projects shown last, the newest first; some may be gone.
    pub(super) fn recent_projects(&self) -> impl Iterator<Item = ProjectId> + '_ {
        self.recent.0.iter().copied()
    }

    /// The project shown is the newest one; the ones removed since give their place up. Those
    /// of all windows are the newest, in whichever order they came.
    pub(super) fn note_shown(&mut self) {
        let is_noted =
            |shown| self.recent_projects().take(1 + self.others.len()).any(|id| id == shown);
        let Some(shown) = self.shown.filter(|shown| !is_noted(*shown)) else { return };
        if self.state.is_synced && self.state.has_project(shown) {
            self.recent.0.retain(|id| *id != shown && self.state.has_project(*id));
            self.recent.0.insert(0, shown);
            self.recent.0.truncate(self.most_recent());
        }
    }

    /// Tells the settings, if they are open.
    pub(super) fn tell_recent(&mut self) {
        let recent = self.recent.0.iter().copied().take(self.most_recent()).collect();
        self.settings_news(&SettingsNews::Recent(recent));
    }

    /// Stores the window's state for the next launch. A project that the daemon does not have was
    /// removed; until it told which ones there are, nothing is known of them.
    pub(super) fn save_state(&self) {
        let is_there = |text: &str| {
            let id = Uuid::parse_str(text).ok().map(ProjectId);
            !self.state.is_synced || id.is_some_and(|id| self.state.has_project(id))
        };
        let file = self.places.window_state();
        let kept = (self.most_recent(), is_there);
        super::startup::save_window_state(file, self.state_to_keep(), kept);
    }

    /// The window's state to keep for the next launch.
    pub(super) fn state_to_keep(&self) -> WindowState {
        let recent = self.recent.0.iter().take(self.most_recent());
        let recent_projects = recent.map(|id| id.0.to_string()).collect();
        let state = self.window_state.clone().with_recent_projects(recent_projects);
        state.with_kept_sessions(self.ending.has_kept_sessions)
    }
}
