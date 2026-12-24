//! The *process running* dot of the sidebar (`FR-UI-015`, `docs/09` §10): it beats once a second
//! while a command runs and the window has the keyboard, with one timer for all, which stops
//! while no such dot is on screen; with transitions off it only has its color.

use std::time::Duration;

use ferrum_render::Rect;

use super::WindowView;
use super::settings::Motion;
use crate::action::{Action, Wake};
use crate::layout::SidebarMode;
use crate::terminal::WindowFocus;
use crate::widgets::sidebar::Beat;

/// The time between two steps (`docs/09` §10: "1 Hz tick").
const TICK: Duration = Duration::from_secs(1);

impl WindowView {
    /// Whether the dots beat now.
    fn spins(&self) -> bool {
        self.window_focus == WindowFocus::Focused
            && self.settings.motion == Motion::Full
            && self.model.is_connected
            && self.are_dots_shown()
    }

    /// Whether a dot that beats is on screen: the rail has none.
    fn are_dots_shown(&self) -> bool {
        let over = self.layers.overlay.as_ref().map(crate::overlay::Overlay::rect);
        let is_covered = |row: Rect| {
            over.is_some_and(|o| {
                let is_across = o.x <= row.x && row.right() <= o.right();
                is_across && o.y <= row.y && row.bottom() <= o.bottom()
            })
        };
        self.spec.sidebar != SidebarMode::Rail
            && self
                .sidebar
                .beating(&self.model, self.sidebar_place())
                .any(|(_, row)| !is_covered(row))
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
        let next = match self.sidebar.beat() {
            Beat::Full if self.spins() => Beat::Small,
            _ => Beat::Full,
        };
        if next != self.sidebar.beat() {
            self.sidebar.set_beat(next);
            out.push(Action::Redraw);
        }
        self.sync_spinner(out);
    }
}
