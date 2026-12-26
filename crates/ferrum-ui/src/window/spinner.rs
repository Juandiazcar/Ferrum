//! The *process running* dot of the sidebar (`FR-UI-015`, `docs/09` §10): it beats once a second
//! while a command runs and the window has the keyboard, with one timer for all, which stops
//! while no such dot can be seen; with transitions off it only has its color.

use std::time::Duration;

use ferrum_render::Rect;

use super::WindowView;
use super::settings::Motion;
use crate::action::{Action, Wake};
use crate::geometry::Point;
use crate::layout::SidebarMode;
use crate::terminal::WindowFocus;
use crate::widgets::set_aside::SetAsideCard;
use crate::widgets::sidebar::Beat;

/// The time between two steps (`docs/09` §10: "1 Hz tick").
const TICK: Duration = Duration::from_secs(1);

/// Where something is drawn over the sidebar.
#[derive(Debug, Clone, Copy)]
pub(super) struct Covers(pub(super) [Option<Rect>; 4]);

impl Covers {
    /// Whether a pixel of `rect` can be seen.
    pub(super) fn show(&self, rect: Rect) -> bool {
        let is_seen = |x, y| !self.0.iter().flatten().any(|over| Point::new(x, y).is_in(*over));
        (rect.y..rect.bottom()).any(|y| (rect.x..rect.right()).any(|x| is_seen(x, y)))
    }
}

impl WindowView {
    /// Whether the dots beat now.
    fn spins(&self) -> bool {
        self.window_focus == WindowFocus::Focused
            && self.settings.motion == Motion::Full
            && self.model.is_connected
            && self.are_dots_shown()
    }

    /// Whether a part of a dot that beats can be seen: the rail has none, and what is drawn over
    /// the sidebar may cover them.
    fn are_dots_shown(&self) -> bool {
        if self.spec.sidebar == SidebarMode::Rail {
            return false;
        }
        let size = (self.spec.scale, &self.settings.chrome);
        let mut dots = self.sidebar.beating(&self.model, self.sidebar_place(), size).peekable();
        if dots.peek().is_none() {
            return false;
        }
        let covers = self.sidebar_covers();
        dots.any(|(_, _, dot)| covers.show(dot))
    }

    /// What is drawn over the sidebar.
    pub(super) fn sidebar_covers(&self) -> Covers {
        Covers([
            self.layers.overlay.as_ref().map(crate::overlay::Overlay::rect),
            self.layers.tooltip.as_ref().map(|(_, rect)| *rect),
            self.set_aside.card.as_ref().map(SetAsideCard::rect),
            self.ended_details().map(|(_, details)| details.rect),
        ])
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
            if self.are_dots_shown() {
                out.push(Action::Redraw);
            }
        }
        self.sync_spinner(out);
    }
}
