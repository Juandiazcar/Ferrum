//! The *process running* dot of the sidebar (`FR-UI-015`, `docs/09` §10): it beats once a second
//! while a command runs and the window has the keyboard, with one timer for all; with transitions
//! off it only has its color.

use std::time::Duration;

use super::WindowView;
use super::settings::Motion;
use crate::action::{Action, Wake};
use crate::terminal::WindowFocus;

/// The time between two steps (`docs/09` §10: "1 Hz tick").
const TICK: Duration = Duration::from_secs(1);

impl WindowView {
    /// Whether the dots beat now.
    fn spins(&self) -> bool {
        self.window_focus == WindowFocus::Focused
            && self.settings.motion == Motion::Full
            && self.model.is_connected
            && self.model.projects.iter().flat_map(|p| &p.sessions).any(|s| s.chips.is_busy)
    }

    /// Asks for the next step when the dots beat and none is asked for.
    pub(super) fn sync_spinner(&mut self, out: &mut Vec<Action>) {
        if !self.spinner_armed && self.spins() {
            self.spinner_armed = true;
            out.push(Action::Wake(Wake::Spinner, TICK));
        }
    }

    /// The timer fired.
    pub(super) fn step_spinner(&mut self, out: &mut Vec<Action>) {
        self.spinner_armed = false;
        if self.spins() {
            self.sidebar.beat();
        } else {
            self.sidebar.rest();
        }
        out.push(Action::Redraw);
        self.sync_spinner(out);
    }
}
