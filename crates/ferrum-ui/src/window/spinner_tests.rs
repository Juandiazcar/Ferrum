//! The dots of the sessions that run a command (`FR-UI-015`): when they beat, and what a step
//! paints (NFR-PERF-06: no timer while nothing on screen changes).

use std::time::{Duration, Instant};

use ferrum_config::{DotSize, FocusRing, RowHeight};

use super::ended_tests::{SIZE, change};
use super::pane_tests::{Pane, side_by_side};
use super::spinner::Covers;
use super::*;
use crate::Command;
use crate::action::Wake;
use crate::model::{SessionEntry, SessionState, SetAsideFile, StartFailure};
use crate::widgets::Click;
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
    assert_eq!((dot.width, dot.height, dot.y), (8, 8, row.y + (row.height - 8) / 2));
    assert_ne!(full, small, "it is smaller");
    let _next = step(&mut pane);
    let (_dot, again) = paint(&mut pane, 1);
    assert!(again == full, "and back over the same background");
    let _next = step(&mut pane);
    assert!(paint(&mut pane, 0).1 == small, "painting everything gives the same");
}

/// Tells of a file set aside.
fn tell(pane: &mut Pane) {
    let file = SetAsideFile { path: "/home/somebody/settings.toml".into(), backup: "bad-1".into() };
    let model = Model { set_aside: vec![file; 4], ..pane.view.model().clone() };
    pane.view.set_model(model);
    pane.view.prepare(&pane.glyphs, &mut Vec::new()).unwrap();
}

fn fail(entry: &mut SessionEntry) {
    entry.state = SessionState::Failed;
    let (reason, command) = ("no such file ".repeat(20), "fihs -l".to_owned());
    entry.details.start_failure = Some(StartFailure { reason, command });
}

fn dot(pane: &Pane) -> Rect {
    let size = (pane.view.spec.scale, &pane.view.settings.chrome);
    let place = pane.view.sidebar_place();
    pane.view.sidebar.beating(pane.view.model(), place, size).next().unwrap().2
}

/// The second session of the model runs a command.
fn busy_second(pane: &mut Pane) -> Vec<Action> {
    let mut model = pane.view.model().clone();
    busy(&mut model.projects[0].sessions[1]);
    pane.view.set_model(model);
    let mut out = Vec::new();
    pane.view.prepare(&pane.glyphs, &mut out).unwrap();
    out
}

/// A window and what covers the dot in it.
type Cover<'a> = ((u32, u32), &'a dyn Fn(&mut Pane));

/// NFR-PERF-06: whatever lies over the dot ends the beat, and its last step paints nothing.
#[test]
fn a_covered_dot_does_not_beat() {
    let menu = |pane: &mut Pane| {
        let place = pane.view.sidebar_place();
        let row = pane.view.sidebar.rect_of(pane.view.model(), place, SidebarRow::Project(0));
        let point = Point::new(4, row.unwrap().y + 4);
        let click =
            Click { button: crate::widgets::PointerButton::Right, point, at: Instant::now() };
        pane.event(&UiEvent::Button(click, ButtonState::Pressed));
    };
    let panel = |pane: &mut Pane| drop(change(pane, fail));
    let notice: fn(&mut Pane) = tell;
    let covers: [Cover<'_>; 6] = [
        (SIZE, &menu),
        ((560, 210), &notice),
        ((480, 300), &notice),
        ((400, 300), &notice),
        ((560, 210), &panel),
        ((480, 260), &panel),
    ];
    for (size, cover) in covers {
        let mut pane = Pane::new(size, None);
        assert_eq!(ticks(&busy_second(&mut pane)), 1, "{size:?}");
        assert_eq!(step(&mut pane), (1, true), "{size:?}: it is small");
        let at = dot(&pane);
        cover(&mut pane);
        assert!(!pane.view.sidebar_covers().show(at), "{size:?} {at:?}");
        assert_eq!(step(&mut pane), (0, false), "{size:?}");
    }
}

#[test]
fn a_dot_covered_in_part_beats_and_so_does_one_that_is_seen_again() {
    let mut pane = Pane::new((560, 210), None);
    tell(&mut pane);
    assert_eq!(ticks(&busy_second(&mut pane)), 0);
    let covers = |x| Covers([Some(Rect::new(0, 0, x, 50)), None, None, None]);
    assert!(covers(17).show(Rect::new(10, 10, 8, 8)) && !covers(18).show(Rect::new(10, 10, 8, 8)));
    let model = Model { set_aside: Vec::new(), ..pane.view.model().clone() };
    pane.view.set_model(model);
    let mut out = Vec::new();
    pane.view.prepare(&pane.glyphs, &mut out).unwrap();
    assert_eq!(ticks(&out), 1);
}

/// `docs/09` §12: the window is frozen while the daemon is away.
#[test]
fn no_dot_beats_while_the_daemon_is_away() {
    let mut pane = Pane::new(SIZE, None);
    let _asked = change(&mut pane, busy);
    pane.view.set_model(Model { is_connected: false, ..pane.view.model().clone() });
    assert_eq!(step(&mut pane), (0, false));
}

/// What a frame paints over the last one, which must look as painted from nothing.
#[cfg(not(miri))]
struct Screen((u32, u32), Vec<u32>);

#[cfg(not(miri))]
impl Screen {
    fn new(pane: &mut Pane, size: (u32, u32)) -> Self {
        let mut screen = Self(size, vec![0; (size.0 * size.1) as usize]);
        screen.paint(pane, 0);
        screen
    }

    fn paint(&mut self, pane: &mut Pane, age: u8) -> Vec<Rect> {
        let Self(size, pixels) = self;
        let mut target = ferrum_render::Target::new(pixels, size.0, size.1).unwrap();
        pane.view.paint(&mut pane.glyphs, &mut target, age).to_vec()
    }

    /// Paints a frame and compares it with all of it painted anew; gives its damage.
    fn next(&mut self, pane: &mut Pane, what: &str) -> Vec<Rect> {
        let damage = self.paint(pane, 1);
        let anew = Self::new(pane, self.0);
        let differ = self.1.iter().zip(&anew.1).filter(|(now, anew)| now != anew).count();
        assert_eq!(differ, 0, "{what}: pixels unlike a fresh paint, damage {damage:?}");
        damage
    }
}

/// `docs/09` §10: the ring of the keyboard's row stays whole.
#[test]
#[cfg(not(miri))]
fn a_beat_leaves_the_focus_ring_whole() {
    let mut settings = Settings::default();
    for dot_size in [8, 16] {
        settings.appearance.chrome.dot_size = DotSize::new(dot_size).unwrap();
        settings.appearance.chrome.row_height = RowHeight::new(20).unwrap();
        settings.appearance.chrome.focus_ring = FocusRing::new(4).unwrap();
        let mut pane = Pane::with(&settings, SIZE, None);
        let _asked = change(&mut pane, busy);
        pane.view.set_focus(Some(FocusStop::Row(SidebarRow::Session(0, 0))));
        let mut screen = Screen::new(&mut pane, SIZE);
        for _ in 0..2 {
            assert_eq!(step(&mut pane), (1, true));
            let dot = dot(&pane);
            assert_eq!(screen.next(&mut pane, "the ring"), [dot]);
        }
    }
}

/// No card is painted again for a beat, nor blended over itself when it is.
#[test]
#[cfg(not(miri))]
fn a_beat_paints_no_card() {
    for size in [SIZE, (700, 330)] {
        let mut pane = Pane::new(size, Some(side_by_side()));
        let _failed = change(&mut pane, fail);
        tell(&mut pane);
        assert_eq!(ticks(&busy_second(&mut pane)), 1);
        let mut screen = Screen::new(&mut pane, size);
        for _ in 0..4 {
            assert_eq!(step(&mut pane), (1, true));
            let dot = dot(&pane);
            assert_eq!(screen.next(&mut pane, "a beat"), [dot], "{size:?}");
        }
        let mut hover = |pane: &mut Pane, is_button: &dyn Fn(&Pane, Point) -> bool| {
            let mut points = (0..size.1)
                .step_by(4)
                .flat_map(|y| (0..size.0).step_by(4).map(move |x| Point::new(x, y)));
            let at = points.find(|at| is_button(pane, *at)).unwrap();
            let _moved = pane.event(&UiEvent::PointerMoved(at));
            assert_ne!(screen.next(pane, "a button under the pointer"), []);
        };
        let notice = |pane: &Pane, at| pane.view.set_aside.card.as_ref().unwrap().hit(at).is_some();
        hover(&mut pane, &notice);
        pane.view.set_model(Model { set_aside: Vec::new(), ..pane.view.model().clone() });
        pane.view.prepare(&pane.glyphs, &mut Vec::new()).unwrap();
        hover(&mut pane, &|pane, at| pane.view.ended.cards[0].hit(at).is_some());
    }
}

/// What is painted under a card brings the card with it, whole and once.
#[test]
#[cfg(not(miri))]
fn a_card_is_painted_again_over_what_changed_under_it() {
    let mut pane = Pane::new(SIZE, None);
    tell(&mut pane);
    let mut screen = Screen::new(&mut pane, SIZE);
    let card = pane.view.set_aside.card.as_ref().unwrap().rect();
    let viewport = pane.view.pane_view(SessionId(1)).unwrap().grid_size().unwrap();
    let snapshot = tests::snapshot(SessionId(1), viewport, ferrum_proto::Modes::default());
    pane.view.apply(&snapshot, &mut Vec::new()).unwrap();
    assert!(screen.next(&mut pane, "rows under the card").contains(&card));

    let model = Model { focused: None, layout: None, projects: Vec::new(), ..Model::default() };
    pane.view.set_model(Model { is_connected: true, ..model });
    pane.view.prepare(&pane.glyphs, &mut Vec::new()).unwrap();
    let mut screen = Screen::new(&mut pane, SIZE);
    assert_eq!(screen.next(&mut pane, "nothing changed"), [], "the empty state's card");
}

/// Of two dots the covered one is left alone.
#[test]
#[cfg(not(miri))]
fn a_beat_paints_only_the_dots_that_can_be_seen() {
    let mut pane = Pane::new(SIZE, None);
    let _asked = change(&mut pane, busy);
    let _asked = busy_second(&mut pane);
    let size = (pane.view.spec.scale, &pane.view.settings.chrome);
    let place = pane.view.sidebar_place();
    let beating: Vec<_> = pane.view.sidebar.beating(pane.view.model(), place, size).collect();
    let [(_, _, shown), (_, row, covered)] = beating[..] else { panic!("{beating:?}") };
    let entry = &pane.view.model().projects[0].sessions[0];
    let tooltip = Tooltip::new(entry, Point::new(row.x, row.y), 0);
    pane.view.layers.tooltip = Some((tooltip, row));
    let mut screen = Screen::new(&mut pane, SIZE);
    let before = screen.1.clone();
    assert_eq!(step(&mut pane), (1, true));
    let _damage = screen.next(&mut pane, "a beat beside a tooltip");
    let changed = |dot: Rect| {
        let rows = (dot.y..dot.bottom()).map(|y| (y * SIZE.0 + dot.x) as usize);
        let width = dot.width as usize;
        rows.map(|at| at..at + width).any(|row| before[row.clone()] != screen.1[row])
    };
    assert!(changed(shown) && !changed(covered));
}

/// A presenter that swaps two buffers hands over the one before the last.
#[test]
#[cfg(not(miri))]
fn a_card_leaves_both_buffers() {
    let mut pane = Pane::new(SIZE, Some(side_by_side()));
    let run = |pane: &mut Pane, buffers: &mut [Screen; 2], what: &str| {
        for turn in 0..4 {
            buffers[turn % 2].paint(pane, 2);
        }
        let anew = Screen::new(pane, SIZE);
        for buffer in buffers {
            let differ = buffer.1.iter().zip(&anew.1).filter(|(now, anew)| now != anew).count();
            assert_eq!(differ, 0, "{what}");
        }
    };
    let mut buffers = [Screen::new(&mut pane, SIZE), Screen::new(&mut pane, SIZE)];
    let _failed = change(&mut pane, fail);
    run(&mut pane, &mut buffers, "a card comes");
    tell(&mut pane);
    run(&mut pane, &mut buffers, "a notice comes");
    pane.view.set_model(Model { set_aside: Vec::new(), ..pane.view.model().clone() });
    pane.view.prepare(&pane.glyphs, &mut Vec::new()).unwrap();
    run(&mut pane, &mut buffers, "the notice goes");
    let _runs = change(&mut pane, |entry| entry.state = SessionState::Running);
    run(&mut pane, &mut buffers, "the card goes");
}
