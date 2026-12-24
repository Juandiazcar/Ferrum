//! The dots of the sessions that run a command (`FR-UI-015`): when they beat, and what a step
//! paints (NFR-PERF-06: no timer while nothing on screen changes).

use std::time::Duration;

use super::ended_tests::{SIZE, change};
use super::pane_tests::Pane;
use super::*;
use crate::Command;
use crate::action::Wake;
use crate::model::{SessionEntry, SessionState};
use crate::widgets::sidebar::SidebarRow;

/// How many next steps `out` asks for.
fn ticks(out: &[Action]) -> usize {
    let tick = Action::Wake(Wake::Spinner, Duration::from_secs(1));
    out.iter().filter(|a| **a == tick).count()
}

/// The timer fires: how many next steps it asks for, and whether it asks for a frame.
fn step(pane: &mut Pane) -> (usize, bool) {
    let mut out = Vec::new();
    pane.view.wake(Wake::Spinner, &mut out);
    pane.view.prepare(&pane.glyphs, &mut out).unwrap();
    (ticks(&out), out.contains(&Action::Redraw))
}

fn busy(entry: &mut SessionEntry) {
    entry.chips.is_busy = true;
}

#[test]
fn one_timer_beats_the_dots_while_a_command_runs_in_the_focused_window() {
    let mut pane = Pane::new(SIZE, None);
    assert_eq!(ticks(&change(&mut pane, busy)), 1);
    let still = pane.view.sidebar.clone();
    assert_eq!(step(&mut pane), (1, true), "one for the next step");
    assert_ne!(pane.view.sidebar, still, "the dot changed");
    let _unfocused = pane.event(&UiEvent::Focus(WindowFocus::Unfocused));
    assert_eq!(step(&mut pane), (0, true), "none without the keyboard");
    assert_eq!(pane.view.sidebar, still);
    assert_eq!(ticks(&pane.event(&UiEvent::Focus(WindowFocus::Focused))), 1);
    let _done = change(&mut pane, |entry| entry.chips.is_busy = false);
    assert_eq!(step(&mut pane), (0, false), "none once it ended");
}

#[test]
fn an_ended_session_does_not_beat_whatever_its_shell_said_last() {
    for state in [SessionState::Exited, SessionState::Killed, SessionState::Failed] {
        let mut pane = Pane::new(SIZE, None);
        let out = change(&mut pane, |entry| (entry.state, entry.chips.is_busy) = (state, true));
        assert_eq!(ticks(&out), 0, "{state:?}");
    }
}

#[test]
fn no_timer_runs_while_no_dot_is_on_screen() {
    let mut rail = Pane::new(SIZE, None);
    let _rail = rail.command(Command::ToggleSidebar);
    assert_eq!(ticks(&change(&mut rail, busy)), 0, "the rail shows none");
    assert_eq!(ticks(&rail.command(Command::ToggleSidebar)), 1);

    let mut collapsed = Pane::new(SIZE, None);
    let project = SidebarRow::Project(0);
    let model = collapsed.view.model().clone();
    collapsed.view.sidebar.click(&model, project, &mut Vec::new());
    assert_eq!(ticks(&change(&mut collapsed, busy)), 0, "nor does a collapsed project");

    let mut low = Pane::new((SIZE.0, 140), None);
    assert_eq!(ticks(&change(&mut low, busy)), 0, "nor a sidebar with no room for the row");
}

/// `FR-TERM-009`: the percentage is on screen, in the row of its session.
#[test]
#[cfg(not(miri))] // tiny-skia, as the other paint tests
fn the_progress_is_painted_in_percent() {
    let shown = |progress| {
        let mut pane = Pane::new(SIZE, None);
        let _asked = change(&mut pane, |entry| entry.chips.progress = progress);
        let mut pixels = vec![0; (SIZE.0 * SIZE.1) as usize];
        let mut target = ferrum_render::Target::new(&mut pixels, SIZE.0, SIZE.1).unwrap();
        pane.view.paint(&mut pane.glyphs, &mut target, 0);
        pixels
    };
    let (none, some) = (shown(None), shown(Some(42)));
    assert!(none != some && some != shown(Some(43)));
}

#[test]
fn with_reduced_motion_the_dot_only_has_its_color() {
    let mut settings = Settings::default();
    settings.appearance.reduced_motion = true;
    let mut pane = Pane::with(&settings, SIZE, None);
    assert_eq!(ticks(&change(&mut pane, busy)), 0);
}

#[test]
#[cfg(not(miri))] // tiny-skia, as the other paint tests
fn a_step_paints_the_dot_and_nothing_else() {
    let mut pane = Pane::new(SIZE, None);
    let _asked = change(&mut pane, busy);
    let mut pixels = vec![0; (SIZE.0 * SIZE.1) as usize];
    let mut paint = |pane: &mut Pane, age: u8| {
        let mut target = ferrum_render::Target::new(&mut pixels, SIZE.0, SIZE.1).unwrap();
        let damage = pane.view.paint(&mut pane.glyphs, &mut target, age).to_vec();
        (damage, pixels.clone())
    };
    let (_all, full) = paint(&mut pane, 0);
    let _next = step(&mut pane);
    let (damage, small) = paint(&mut pane, 1);
    let row = SidebarRow::Session(0, 0);
    let row = pane.view.sidebar.rect_of(pane.view.model(), pane.view.sidebar_place(), row).unwrap();
    let [dot] = damage[..] else { panic!("only the dot of the one busy session: {damage:?}") };
    assert!(dot.y == row.y && dot.height == row.height && dot.width == 8, "{dot:?}");
    assert_ne!(full, small, "it is smaller");
    let _next = step(&mut pane);
    let (_dot, again) = paint(&mut pane, 1);
    assert!(again == full, "and back over the same background");
    let _next = step(&mut pane);
    assert!(paint(&mut pane, 0).1 == small, "painting everything gives the same");
}
