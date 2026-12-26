//! The model of `window.toml` (`docs/02` §8: "Window state (size, sidebar width) | UI |
//! `state_dir/ferrum/window.toml` | TOML"): what the UI restores when a window opens. It is state,
//! not a setting: the user changes it by resizing and moving the window and dragging the
//! sidebar's edge. Values are range-checked like settings, so a corrupt file falls back to the
//! defaults (`docs/02` §10).

use std::io;
use std::path::Path;
use std::time::SystemTime;

use serde::Serialize;

use crate::edit::CONFIG_WAIT;
use crate::error::ConfigError;
use crate::fields::read_fields;
use crate::schema::Schema;
use crate::settings::SidebarWidth;
use crate::store::{self, Loaded};
use crate::swap;
use crate::value::bounded;

/// File name of the window state inside the per-user state directory.
pub const WINDOW_STATE_FILE: &str = "window.toml";

/// Versions of `window.toml`. Version 1 is the first; there is nothing to migrate yet.
pub const WINDOW_STATE_SCHEMA: Schema = Schema { name: "window", current: 1, migrations: &[] };

bounded!(
    /// Window width in logical pixels. Default 1 440: the reference window of `docs/03` §1, used
    /// on the first run. Bounds: 320 px keeps the 10-column minimum pane beside the rail
    /// (`docs/09` §4); 16 384 px is past any display.
    WindowWidth(u32),
    min = 320,
    max = 16_384,
    default = 1_440
);
bounded!(
    /// Window height in logical pixels. Default 900: the reference window of `docs/03` §1.
    /// Bounds: 200 px keeps the titlebar, three rows and the status bar; 16 384 px.
    WindowHeight(u32),
    min = 200,
    max = 16_384,
    default = 900
);

/// The restored window state.
#[derive(Debug, Clone, PartialEq, Default, Serialize)]
#[non_exhaustive]
pub struct WindowState {
    /// Inner width.
    pub width: WindowWidth,
    /// Inner height.
    pub height: WindowHeight,
    /// Outer position (physical pixels of the desktop), when known; the UI clamps it to a
    /// visible display.
    pub position: Option<(i32, i32)>,
    /// Sidebar width (`docs/09` §1: resizable 160–420 px); `None` uses the appearance setting.
    pub sidebar_width: Option<SidebarWidth>,
    /// Ids of the projects shown last, the newest first; the settings list as many as
    /// `projects.recent_projects` says (`docs/09` §8).
    pub recent_projects: Vec<String>,
    /// Sessions that should have ended with the app go on, for the daemon could not be told
    /// (`window.keep_sessions_on_close`); the next launch says so.
    pub has_kept_sessions: bool,
}

read_fields!(WindowState {
    width,
    height,
    position,
    sidebar_width,
    recent_projects,
    has_kept_sessions
});

impl WindowState {
    /// A state of `width`×`height` logical pixels at `position` with `sidebar_width`; values out
    /// of range are clamped.
    pub fn new(size: (f64, f64), position: Option<(i32, i32)>, sidebar_width: Option<u32>) -> Self {
        // `as` saturates a float to the integer range.
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss, reason = "saturating")]
        let (width, height) = (size.0.round() as u32, size.1.round() as u32);
        let sidebar = sidebar_width.map(|width| {
            let width = u16::try_from(width).unwrap_or(u16::MAX);
            SidebarWidth::new(width.clamp(SidebarWidth::MIN, SidebarWidth::MAX)).unwrap_or_default()
        });
        Self {
            width: WindowWidth::new(width.clamp(WindowWidth::MIN, WindowWidth::MAX))
                .unwrap_or_default(),
            height: WindowHeight::new(height.clamp(WindowHeight::MIN, WindowHeight::MAX))
                .unwrap_or_default(),
            position,
            sidebar_width: sidebar,
            recent_projects: Vec::new(),
            has_kept_sessions: false,
        }
    }

    /// The same, saying whether sessions that should have ended go on.
    #[must_use]
    pub fn with_kept_sessions(self, has_kept_sessions: bool) -> Self {
        Self { has_kept_sessions, ..self }
    }

    /// The same with the ids of these projects.
    #[must_use]
    pub fn with_recent_projects(self, recent_projects: Vec<String>) -> Self {
        Self { recent_projects, ..self }
    }

    /// Loads `path`, setting an unusable file aside ([`store::load_or_recover`]).
    ///
    /// # Errors
    /// See [`store::load_or_recover`].
    pub fn load(path: &Path, now: SystemTime) -> Result<Loaded<Self>, ConfigError> {
        store::load_or_recover(path, &WINDOW_STATE_SCHEMA, now)
    }

    /// Writes the state to `path` when a Ferrum ends: its size and place, and its recent projects
    /// before those another one stored there meanwhile, at most `most` together. Those that
    /// `is_there` denies were removed and go.
    ///
    /// # Errors
    /// [`ConfigError::Io`], `WouldBlock` when another one holds the file for [`CONFIG_WAIT`], or
    /// those of [`Self::load`] and [`Self::save`].
    pub fn keep(
        mut self,
        path: &Path,
        most: usize,
        is_there: impl Fn(&str) -> bool,
    ) -> Result<(), ConfigError> {
        let failed = |error| ConfigError::io(path, error);
        let dir = path.parent().unwrap_or(Path::new(""));
        std::fs::create_dir_all(dir).map_err(failed)?;
        let lock = swap::lock(dir, "window", CONFIG_WAIT).map_err(failed)?;
        let _lock = lock.ok_or_else(|| failed(io::ErrorKind::WouldBlock.into()))?;
        for id in Self::load(path, SystemTime::now())?.value.recent_projects {
            if !self.recent_projects.contains(&id) {
                self.recent_projects.push(id);
            }
        }
        self.recent_projects.retain(|id| is_there(id));
        self.recent_projects.truncate(most);
        self.save(path)
    }

    /// Writes the state atomically to `path`.
    ///
    /// # Errors
    /// See [`store::save`].
    pub fn save(&self, path: &Path) -> Result<(), ConfigError> {
        store::save(path, self, &WINDOW_STATE_SCHEMA)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn two_ferrums_that_end_at_once_keep_the_projects_of_both() {
        let dir = ferrum_testkit::temp::TempDir::new("window-state").unwrap();
        let rounds = if cfg!(miri) { 3 } else { 20 }; // each takes Miri seven seconds
        for round in 0..rounds {
            let path = dir.join(format!("{round}.toml"));
            let start = std::sync::Barrier::new(2);
            let end = |id: &str| {
                let state = WindowState::default().with_recent_projects(vec![id.to_owned()]);
                let _both = start.wait();
                state.keep(&path, 10, |_| true).unwrap();
            };
            std::thread::scope(|scope| {
                scope.spawn(|| end("one"));
                end("two");
            });
            let kept = WindowState::load(&path, SystemTime::UNIX_EPOCH).unwrap().value;
            assert_eq!(kept.recent_projects.len(), 2);
            kept.with_recent_projects(vec!["three".to_owned()]).keep(&path, 1, |_| true).unwrap();
            let kept = WindowState::load(&path, SystemTime::UNIX_EPOCH).unwrap().value;
            assert_eq!(kept.recent_projects, ["three"]);
            kept.with_recent_projects(vec!["four".to_owned()])
                .keep(&path, 10, |id| id != "three")
                .unwrap();
            let kept = WindowState::load(&path, SystemTime::UNIX_EPOCH).unwrap().value;
            assert_eq!(kept.recent_projects, ["four"], "a removed one does not come back");
        }
    }

    #[test]
    fn the_state_round_trips_and_clamps() {
        let dir = ferrum_testkit::temp::TempDir::new("window-state").unwrap();
        let path = dir.join(WINDOW_STATE_FILE);
        let loaded = WindowState::load(&path, SystemTime::UNIX_EPOCH).unwrap();
        assert_eq!(loaded.value, WindowState::default(), "no file: the reference window");
        let state = WindowState::new((1_000.4, 50.0), Some((-20, 30)), Some(9_000));
        assert_eq!((state.width.get(), state.height.get()), (1_000, WindowHeight::MIN));
        assert_eq!(state.sidebar_width.map(SidebarWidth::get), Some(SidebarWidth::MAX));
        let state = state.with_recent_projects(vec!["id".to_owned()]).with_kept_sessions(true);
        state.save(&path).unwrap();
        assert_eq!(WindowState::load(&path, SystemTime::UNIX_EPOCH).unwrap().value, state);
        std::fs::write(&path, "width = 5\n").unwrap();
        let recovered = WindowState::load(&path, SystemTime::UNIX_EPOCH).unwrap();
        assert_eq!(recovered.value, WindowState::default(), "out of range: defaults");
    }
}
