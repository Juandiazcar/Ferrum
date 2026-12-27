//! When the frames of a window are painted (`docs/02` §6), and what a script that times them is
//! told, with windows that need no display. The display's interval is an hour here, so that what
//! waits for it waits for good: no test sleeps, nor depends on how long it takes.

use std::rc::Rc;
use std::time::{Duration, Instant};

use ferrum_ui::Command;
use winit::event::{Ime, WindowEvent};

use super::seen::{open, screen, settle, two};
use super::windows::three;
use super::*;
use crate::ipc::Visibility;
use crate::script::Script;
use crate::window::AppWindow;
use crate::window::fakes::{Asked, Presents};

const HOUR: Duration = Duration::from_secs(3_600);
const MINUTE: Duration = Duration::from_secs(60);

fn window(h: &mut Harness) -> &mut AppWindow {
    h.app.window.as_mut().unwrap()
}

/// How long after now the waiting frame is due.
fn wait(h: &mut Harness) -> Option<Duration> {
    let deadline = window(h).retry.deadline()?;
    Some(deadline.saturating_duration_since(Instant::now()))
}

/// A window that shows sessions 1 and, in the focused pane, 4; it showed no frame yet.
fn shown_window() -> (Harness, Rc<Asked>) {
    let mut h = three(Settings::default());
    let asked = open(&mut h.app);
    h.daemon(&[session(4, 1)]);
    settle(&mut h);
    h.app.pane_action(Action::OpenInSplit(SessionId(4)));
    settle(&mut h);
    settle(&mut h);
    assert_eq!(h.app.focused, Some(SessionId(4)));
    asked.interval.set(Some(HOUR));
    asked.presents.set(Presents::Shown);
    window(&mut h).retry = crate::paint::FrameRetry::default();
    (h, asked)
}

fn redraw(h: &mut Harness) {
    h.app.own_event(&WindowEvent::RedrawRequested);
}

/// `NFR-PERF-04`: the frame of a title that comes between two frames of output waits, and the next
/// rows show it; those never wait for it.
#[test]
fn a_frame_without_rows_goes_with_the_next_rows() {
    let (mut h, asked) = shown_window();
    redraw(&mut h);
    assert_eq!(asked.painted.get(), 1, "the first one");
    redraw(&mut h);
    assert_eq!(asked.painted.get(), 1);
    assert!(wait(&mut h).is_some_and(|wait| wait > MINUTE), "not in the interval of the last one");
    h.daemon(&[screen(4)]);
    assert_eq!((asked.painted.get(), wait(&mut h)), (2, None), "painted with the rows");
}

/// `docs/03` §4: the first notch of a scroll asks for the marks of the scrollbar. A frame of their
/// own takes the buffer that the next notch needs.
#[test]
fn the_marks_of_the_scrollbar_go_with_the_next_frame() {
    let up = KeyEvent::press(Key::Named(NamedKey::PageUp), Modifiers::SHIFT);
    let (mut h, painted) = told_no_prompts(|view, asks| {
        view.handle(&UiEvent::Key(up), asks);
    });
    assert_eq!(painted, 0, "not in a frame of their own");
    assert!(wait(&mut h).is_some_and(|wait| wait < MINUTE), "but soon");
}

/// The notice that a session has no prompt answers a key: it waits for no other frame.
#[test]
fn the_notice_of_no_prompts_is_painted_at_once() {
    let (_, painted) = told_no_prompts(|view, asks| view.command(Command::PromptPrevious, asks));
    assert_eq!(painted, 1);
}

/// The frames painted when the daemon answers that a session has no prompts, after `ask`.
fn told_no_prompts(ask: impl FnOnce(&mut WindowView, &mut Vec<Action>)) -> (Harness, u32) {
    let (mut h, asked) = shown_window();
    window(&mut h).view.set_protocol_minor(PROTOCOL_VERSION.minor);
    let (session_id, numbering) = (SessionId(4), 0);
    let top = DaemonMessage::ScreenTop { session_id, numbering, line: 90 };
    h.daemon(&[top, screen(4)]);
    let painted = asked.painted.get();
    let mut asks = Vec::new();
    let view = &mut h.app.window.as_mut().unwrap().view;
    ask(view, &mut asks);
    view.prepare(&h.app.glyphs, &mut asks).unwrap();
    let request = asks.iter().find_map(|action| match action {
        Action::ListPrompts { request, .. } => Some(*request),
        _ => None,
    });
    let request = request.unwrap_or_else(|| panic!("no question: {asks:?}"));
    let (first_line, previous, next, lines) = (0, None, None, List::default());
    window(&mut h).retry = crate::paint::FrameRetry::default();
    h.daemon(&[DaemonMessage::Prompts {
        session_id,
        request,
        numbering,
        first_line,
        previous,
        next,
        lines,
    }]);
    let painted = asked.painted.get() - painted;
    (h, painted)
}

#[test]
fn a_window_of_another_size_is_painted_at_once() {
    let (mut h, asked) = shown_window();
    redraw(&mut h);
    let size = window(&mut h).window.inner_size();
    h.app.own_event(&WindowEvent::Resized(size));
    redraw(&mut h);
    assert_eq!(asked.painted.get(), 2);
}

/// `docs/02` §6: the window paints once per interval whatever the number of panes with output.
#[test]
fn rows_of_two_panes_are_one_frame() {
    let (mut h, asked) = shown_window();
    h.daemon(&[screen(4), screen(1), screen(1)]);
    assert_eq!(asked.painted.get(), 1, "the pane beside goes with the next frame");
    assert!(wait(&mut h).is_some_and(|wait| wait <= HOUR));
    h.daemon(&[screen(4)]);
    assert_eq!((asked.painted.get(), wait(&mut h)), (2, None));
}

/// The rows of the last frame are followed by others soon, so a title waits half an interval more
/// than after another frame, also when those rows waited for a buffer.
#[test]
fn a_title_waits_for_the_rows_that_follow() {
    for is_late in [false, true] {
        let (mut h, asked) = shown_window();
        h.daemon(&[screen(4)]);
        if is_late {
            asked.presents.set(Presents::Busy);
        }
        h.daemon(&[screen(4)]);
        if is_late {
            assert_eq!(asked.painted.get(), 1, "the compositor has every buffer");
            asked.presents.set(Presents::Shown);
            h.app.wake_up(Instant::now() + HOUR + MINUTE);
        }
        assert_eq!(asked.painted.get(), 2);
        redraw(&mut h);
        assert!(wait(&mut h).unwrap() > HOUR * 2 + MINUTE * 20, "late: {is_late}");
    }
}

/// `NFR-PERF-01`: composed text, and text typed into a search, are drawn by the window itself; they
/// do not wait behind output.
#[test]
fn typed_and_composed_text_never_waits() {
    let (mut h, asked) = shown_window();
    h.daemon(&[screen(4), screen(4)]);
    assert_eq!(asked.painted.get(), 2);
    h.app.own_event(&WindowEvent::Ime(Ime::Preedit("ka".into(), None)));
    redraw(&mut h);
    assert_eq!(asked.painted.get(), 3, "composed");
    let _handled = h.app.dispatch(Action::Command(Command::Find));
    h.app.own_event(&WindowEvent::Ime(Ime::Commit("x".into())));
    redraw(&mut h);
    assert_eq!(asked.painted.get(), 4, "typed");
    redraw(&mut h);
    assert_eq!(asked.painted.get(), 4, "anything else waits");
}

/// `docs/02` §6: where the presenter does not know the display (Linux, Windows) the monitor tells
/// its rate, also after a move to another one.
#[test]
fn the_interval_is_that_of_the_monitor() {
    let (mut h, asked) = shown_window();
    let mut moved_to = |interval, millihertz| {
        asked.interval.set(interval);
        asked.millihertz.set(millihertz);
        h.app.own_event(&WindowEvent::Moved(winit::dpi::PhysicalPosition::new(0, 0)));
        window(&mut h).interval().as_micros()
    };
    assert_eq!(moved_to(None, Some(144_000)), 6_944);
    assert_eq!(moved_to(None, Some(59_940)), 16_683);
    assert_eq!(moved_to(Some(HOUR / 3_600), Some(144_000)), 1_000_000, "the presenter knows it");
    for unknown in [None, Some(0), Some(1_000)] {
        assert_eq!(moved_to(None, unknown), 16_666, "{unknown:?}");
    }
    moved_to(Some(Duration::from_secs(1) / 60), None);
    let daemon = Duration::from_micros(16_666); // `FRAME_60_HZ` of `ferrum-daemon`
    assert_eq!(window(&mut h).interval(), daemon, "one pace, or the rows get ahead of it");
    asked.interval.set(None);
    asked.millihertz.set(Some(144_000));
    let size = window(&mut h).window.inner_size();
    h.app.own_event(&WindowEvent::Resized(size));
    assert_eq!(window(&mut h).interval().as_micros(), 6_944, "a change of the display's mode");
}

/// Nothing tells of another monitor on Wayland, nor of another rate anywhere: it is asked again.
#[test]
fn the_interval_is_asked_again_after_a_second() {
    let (mut h, asked) = shown_window();
    asked.interval.set(None);
    asked.millihertz.set(Some(60_000));
    let now = Instant::now() + MINUTE;
    let mut after = |millis| window(&mut h).interval_at(now + Duration::from_millis(millis));
    let first = after(0);
    asked.millihertz.set(Some(120_000));
    assert_eq!(after(900), first, "not at every frame");
    assert_eq!(after(1_100), first / 2);
}

/// Nothing is painted in a covered window, so what is timed there is void, and says so.
#[test]
fn what_is_timed_in_a_covered_window_ends_at_once() {
    for step in ["latency 2 {}", "scroll 2 {}", "pane-frames 2 {}", "shown {} READY"] {
        let (mut h, _asked) = two(Settings::default());
        let times = h.dir.join("times").display().to_string();
        h.app.script = Some(Script::new(&step.replace("{}", &times)));
        let step = h.app.script.as_ref().unwrap().current().unwrap().clone();
        window(&mut h).visibility = Visibility::Hidden;
        assert!(h.app.timed_step(&step), "{step:?}");
        assert!(h.app.script.unwrap().keystroke.is_none());
    }
}

/// A screen of `session` with `text` in its first row.
fn screen_with(session: u64, text: &str) -> DaemonMessage {
    let DaemonMessage::Snapshot(mut snapshot) = screen(session) else { unreachable!() };
    let style = ferrum_proto::Style::default();
    let cell = ferrum_proto::CellRef { text, width: ferrum_proto::CellWidth::Single, style };
    snapshot.rows.push_row(0, snapshot.viewport.cols, [cell]).unwrap();
    DaemonMessage::Snapshot(snapshot)
}

/// The flood is timed beside the focused pane too, whose own text does not change.
#[test]
fn the_frames_of_every_pane_are_timed() {
    let (mut h, _asked) = shown_window();
    let mut script = Script::new("pane-frames 2 times");
    assert_eq!(script.frames(2), None);
    h.app.script = Some(script);
    let mut is_timed_after = |message| {
        h.daemon(&[message]);
        window(&mut h).presenter.painted_at = Some(Instant::now()); // the fake one paints nothing
        h.app.frame_presented();
        h.app.script.as_mut().unwrap().frames(2).is_some()
    };
    assert!(!is_timed_after(screen(4)), "the first frame");
    assert!(!is_timed_after(screen(4)), "the same text");
    assert!(is_timed_after(screen_with(1, "x")), "the text beside is another one");
}

/// The loop sleeps while a timed notch waits for its frame, as it does for one of the user, and
/// turns while a timed key does, the first one too: revisions are compared by it (`script.rs`).
#[test]
fn a_timed_notch_waits_asleep_and_a_timed_key_awake() {
    for (name, is_asleep, pause) in [
        ("scroll 2 times", true, Some(Instant::now())),
        ("latency 2 times", false, Some(Instant::now())),
        ("latency 2 times", false, None),
    ] {
        let (mut h, _asked) = two(Settings::default());
        let mut script = Script::new(name);
        let step = script.current().unwrap().clone();
        script.resume_at = pause;
        h.app.script = Some(script);
        assert!(!h.app.timed_step(&step), "it waits for the frame");
        assert!(h.app.script.as_ref().unwrap().keystroke.is_some());
        let now = Instant::now();
        assert_eq!(h.app.timers().all(|at| at > now), is_asleep, "{name}");
    }
}
