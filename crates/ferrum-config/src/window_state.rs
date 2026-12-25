//! The model of `window.toml` (`docs/02` §8: "Window state (size, sidebar width) | UI |
//! `state_dir/ferrum/window.toml` | TOML"): what the UI restores when a window opens. It is state,
//! not a setting: the user changes it by resizing and moving the window and dragging the
//! sidebar's edge. Values are range-checked like settings, so a corrupt file falls back to the
//! defaults (`docs/02` §10).

use std::path::Path;
use std::time::SystemTime;

use serde::{Deserialize, Serialize};

use crate::error::ConfigError;
use crate::schema::Schema;
use crate::settings::SidebarWidth;
use crate::store::{self, Loaded};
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
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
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
}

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
        }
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
    fn the_state_round_trips_and_clamps() {
        let dir = ferrum_testkit::temp::TempDir::new("window-state").unwrap();
        let path = dir.join(WINDOW_STATE_FILE);
        let loaded = WindowState::load(&path, SystemTime::UNIX_EPOCH).unwrap();
        assert_eq!(loaded.value, WindowState::default(), "no file: the reference window");
        let state = WindowState::new((1_000.4, 50.0), Some((-20, 30)), Some(9_000));
        assert_eq!((state.width.get(), state.height.get()), (1_000, WindowHeight::MIN));
        assert_eq!(state.sidebar_width.map(SidebarWidth::get), Some(SidebarWidth::MAX));
        let state = state.with_recent_projects(vec!["id".to_owned()]);
        state.save(&path).unwrap();
        assert_eq!(WindowState::load(&path, SystemTime::UNIX_EPOCH).unwrap().value, state);
        std::fs::write(&path, "width = 5\n").unwrap();
        let recovered = WindowState::load(&path, SystemTime::UNIX_EPOCH).unwrap();
        assert_eq!(recovered.value, WindowState::default(), "out of range: defaults");
    }
}
