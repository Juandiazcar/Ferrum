//! The visual bell (`FR-TERM-018`, `docs/09` §5): the border of the pane whose program rang shows
//! the color of the bell's sidebar dot for a moment. With transitions off only the dot tells.

use std::time::Duration;

use ferrum_proto::SessionId;

use super::WindowView;
use super::settings::Motion;
use crate::action::{Action, Wake};

/// How long the border shows it (`docs/09` §5: "120 ms border pulse").
pub const BELL_PULSE: Duration = Duration::from_millis(120);

impl WindowView {
    /// The program of `session` rang: its pane, if one shows it, pulses once.
    pub fn ring(&mut self, session: SessionId, out: &mut Vec<Action>) {
        if self.settings.motion == Motion::Still || self.panes.view(session).is_none() {
            return;
        }
        self.pane_state.ringing = Some(session);
        out.extend([Action::Redraw, Action::Wake(Wake::Bell, BELL_PULSE)]);
    }

    /// The pulse is over.
    pub(super) fn end_ring(&mut self, out: &mut Vec<Action>) {
        if self.pane_state.ringing.take().is_some() {
            out.push(Action::Redraw);
        }
    }
}

#[cfg(test)]
mod tests {
    use ferrum_config::Settings;

    use super::super::pane_tests::{Pane, side_by_side};
    use super::*;

    const SIZE: (u32, u32) = (1_000, 700);

    /// The color of the left border of the pane of session `id`.
    #[cfg(not(miri))]
    fn border(pane: &mut Pane, id: u64) -> u32 {
        let mut pixels = vec![0; (SIZE.0 * SIZE.1) as usize];
        let mut target = ferrum_render::Target::new(&mut pixels, SIZE.0, SIZE.1).unwrap();
        pane.view.paint(&mut pane.glyphs, &mut target, 0);
        let frame = pane.frame(id).rect;
        pixels[((frame.y + frame.height / 2) * SIZE.0 + frame.x) as usize]
    }

    #[test]
    #[cfg(not(miri))] // tiny-skia, as the other paint tests
    fn the_pane_that_rang_pulses_once() {
        let mut pane = Pane::new(SIZE, Some(side_by_side()));
        let quiet = [border(&mut pane, 1), border(&mut pane, 2)];
        let warning = pane.view.theme.chrome.warning.pixel();
        for id in [2, 1] {
            let mut out = Vec::new();
            pane.view.ring(SessionId(id), &mut out);
            assert_eq!(out, [Action::Redraw, Action::Wake(Wake::Bell, BELL_PULSE)]);
            assert_eq!(border(&mut pane, id), warning);
            out.clear();
            pane.view.wake(Wake::Bell, &mut out);
            assert_eq!(out, [Action::Redraw], "no other wake-up");
            assert_eq!([border(&mut pane, 1), border(&mut pane, 2)], quiet);
        }
    }

    #[test]
    fn nothing_pulses_without_a_pane_or_with_transitions_off() {
        let mut out = Vec::new();
        Pane::new(SIZE, Some(side_by_side())).view.ring(SessionId(3), &mut out);
        let mut settings = Settings::default();
        settings.appearance.reduced_motion = true;
        let mut still = Pane::with(&settings, SIZE, Some(side_by_side()));
        still.view.ring(SessionId(1), &mut out);
        assert_eq!(out, [], "no redraw and no timer");
    }
}
