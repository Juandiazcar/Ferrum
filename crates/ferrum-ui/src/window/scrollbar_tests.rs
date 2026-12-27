//! The scrollbar, the *Scroll to bottom* chip and prompt navigation in the window (`docs/09` §5).

use std::time::Instant;

use ferrum_proto::{CellRef, CellWidth, DaemonMessage, FindOutcome, List, RowBlock, Style};
use ferrum_render::Rect;

use super::search_tests::{CTRL_SHIFT, SESSION, TOP, Window, damage};
use super::sidebar_tests::SIZE;
use super::*;
use crate::input::{Modifiers, NamedKey};
use crate::widgets::{Click, PointerButton};
use crate::{Command, Wake};

/// The daemon's answer to a scroll: `total` lines of history.
fn history(total: u32) -> DaemonMessage {
    DaemonMessage::HistoryWindow {
        session_id: SESSION,
        start: 0,
        total,
        rows: RowBlock::new(),
        has_more: false,
    }
}

fn prompts(request: u64, previous: Option<u64>, lines: &[u64]) -> DaemonMessage {
    prompts_from(0, request, previous, lines)
}

/// The same with `first_line` as the oldest line left.
fn prompts_from(
    first_line: u64,
    request: u64,
    previous: Option<u64>,
    lines: &[u64],
) -> DaemonMessage {
    DaemonMessage::Prompts {
        session_id: SESSION,
        request,
        numbering: 0,
        first_line,
        previous,
        next: None,
        lines: List::new(lines.to_vec()).unwrap(),
    }
}

fn listed(out: &[Action]) -> Vec<(u64, u64)> {
    out.iter()
        .filter_map(|action| match action {
            Action::ListPrompts { session: SESSION, request, line } => Some((*request, *line)),
            _ => None,
        })
        .collect()
}

/// Whether the timer of the marks was asked for.
fn is_paced(out: &[Action]) -> bool {
    out.iter().any(|action| matches!(action, Action::Wake(Wake::Marks, _)))
}

fn wakes(out: &[Action]) -> usize {
    out.iter().filter(|action| matches!(action, Action::Wake(Wake::Scrollbar, _))).count()
}

/// The strip of the pane the bar is on.
fn strip(window: &Window) -> Rect {
    let pane = window.view.terminal().unwrap().pane();
    Rect { x: pane.right() - 6, width: 6, ..pane }
}

/// Whether the bar is painted: the damage of a frame over an unchanged pane has its strip.
fn is_shown(window: &mut Window) -> bool {
    let _settled = window.paint(1);
    let strip = strip(window);
    window.paint(1).1.contains(&strip)
}

/// Whether a prompt mark is painted: the accent at the bar's left edge.
fn has_mark(window: &mut Window) -> bool {
    let accent = window.view.theme.chrome.accent.pixel();
    let area = strip(window);
    let pixels = window.paint(0).0;
    (area.y..area.bottom()).any(|y| pixels[(y * SIZE.0 + area.x) as usize] == accent)
}

fn click(window: &mut Window, point: Point, state: ButtonState) -> Vec<Action> {
    let click = Click { button: PointerButton::Left, point, at: Instant::now() };
    window.event(&UiEvent::Button(click, state))
}

fn page_up(window: &mut Window) -> Vec<Action> {
    window.named(NamedKey::PageUp, Modifiers::SHIFT)
}

/// `docs/03` §4: the first notch of a scroll is a frame like the others, not a whole repaint.
#[test]
#[cfg(not(miri))]
fn the_bar_that_appears_repaints_only_its_pane() {
    let mut window = Window::new(ferrum_proto::SEARCH_MINOR);
    assert!(!is_shown(&mut window));
    let _asked = page_up(&mut window);
    window.daemon(&history(400));
    let damage = window.paint(1).1;
    assert!(damage.contains(&strip(&window)), "the bar shows");
    let pane = window.view.terminal().unwrap().pane();
    assert!(damage.iter().all(|rect| rect.intersect(&pane) == *rect), "{damage:?}, {pane:?}");
}

/// The same with the `…` of the pane under the pointer: neither takes the other for something that
/// moved over the text.
#[test]
#[cfg(not(miri))]
fn the_bar_that_appears_beside_the_more_button_repaints_only_itself() {
    let mut window = Window::new(ferrum_proto::SEARCH_MINOR);
    let pane = window.view.terminal().unwrap().pane();
    let middle = Point::new(pane.x + pane.width / 2, pane.y + pane.height / 2);
    let _over = window.event(&UiEvent::PointerMoved(middle));
    assert!(window.view.more_button().is_some());
    let _settled = (window.paint(1), window.paint(1));
    let _asked = page_up(&mut window);
    window.daemon(&history(400));
    let damage = window.paint(1).1;
    assert!(damage.contains(&strip(&window)), "the bar shows");
    let area = |rect: &Rect| u64::from(rect.width) * u64::from(rect.height);
    let painted: u64 = damage.iter().map(area).sum();
    assert!(painted < area(&pane) / 2, "{damage:?}, {pane:?}");
}

/// `docs/09` §5: it appears on scroll, asks for its marks once, and one timer takes it away.
#[test]
#[cfg_attr(miri, ignore = "tiny-skia, as the other paint tests")]
fn the_bar_appears_on_scroll_and_goes_after_a_while() {
    let mut window = Window::new(ferrum_proto::SEARCH_MINOR);
    assert!(!is_shown(&mut window));
    let out = page_up(&mut window);
    assert_eq!((wakes(&out), listed(&out).len()), (1, 1), "{out:?}");
    let request = listed(&out)[0].0;
    window.daemon(&history(400));
    assert!(is_shown(&mut window));
    let out = page_up(&mut window);
    assert_eq!((wakes(&out), listed(&out).len()), (1, 0), "a later end, the same marks");
    window.daemon(&prompts(request, None, &[150, 300]));
    assert!(is_shown(&mut window));
    assert!(has_mark(&mut window), "the prompts");

    let mut out = Vec::new();
    window.view.wake(Wake::Scrollbar, &mut out);
    assert_eq!(out, [Action::Redraw]);
    assert!(!is_shown(&mut window));
    out.clear();
    window.view.wake(Wake::Scrollbar, &mut out);
    assert_eq!(out, [], "nothing to hide, no frame");
}

#[test]
#[cfg_attr(miri, ignore = "tiny-skia, as the other paint tests")]
fn output_does_not_show_the_bar_and_a_hover_does() {
    let mut window = Window::new(ferrum_proto::SEARCH_MINOR);
    page_up(&mut window);
    window.daemon(&history(400));
    window.view.wake(Wake::Scrollbar, &mut Vec::new());
    assert_eq!(wakes(&window.output()), 0);
    assert!(!is_shown(&mut window));

    let area = strip(&window);
    let on_bar = Point::new(area.x + 1, area.y + area.height / 2);
    let out = window.event(&UiEvent::PointerMoved(on_bar));
    assert!(out.contains(&Action::SetCursor(crate::CursorIcon::Default)));
    assert!(is_shown(&mut window));
    window.event(&UiEvent::PointerLeft);
    assert!(!is_shown(&mut window));
}

/// The pointer finds the bar of a session that never scrolled: what it needs is asked for.
#[test]
#[cfg_attr(miri, ignore = "tiny-skia, as the other paint tests")]
fn a_hover_shows_the_bar_before_any_scroll() {
    let mut window = Window::new(ferrum_proto::SEARCH_MINOR);
    let area = strip(&window);
    let on_bar = Point::new(area.x + 1, area.y + area.height / 2);
    let out = window.event(&UiEvent::PointerMoved(on_bar));
    let asked = listed(&out);
    assert_eq!(asked.len(), 1, "{out:?}");
    window.daemon(&prompts(asked[0].0, None, &[150]));
    assert!(is_shown(&mut window));
    assert!(has_mark(&mut window));
    let out = click(&mut window, on_bar, ButtonState::Pressed);
    assert!(!out.iter().any(|action| matches!(action, Action::Select { .. })));
    assert!(window.offset() > 0, "a press moves the thumb there");
}

/// While the bar is wanted its marks follow the output, at the pace of the search's refresh, one
/// question at a time; with no output, or no bar, nothing wakes the window (`AC-PERF-06`).
#[test]
fn the_marks_follow_the_output_at_a_bounded_pace() {
    let mut window = Window::searching("a");
    let out = window.answer(FindOutcome::Complete, &[TOP + 1]);
    assert!(is_paced(&out));
    let request = listed(&out)[0].0;
    window.daemon(&prompts(request, None, &[150]));
    assert_eq!(listed(&window.output()), [], "the timer runs");
    assert_eq!(listed(&window.output()), []);
    let wake = |window: &mut Window| {
        let mut out = Vec::new();
        window.view.wake(Wake::Marks, &mut out);
        window.view.prepare(&window.glyphs, &mut out).unwrap();
        out
    };
    let out = wake(&mut window);
    assert_eq!((listed(&out).len(), is_paced(&out)), (1, true));
    let out = wake(&mut window);
    assert_eq!((listed(&out).len(), is_paced(&out)), (0, false), "one question, and rest");
    // Its answer comes after more output: the marks are asked for again.
    window.output();
    let out = window.daemon(&prompts(request + 1, None, &[150]));
    assert_eq!((listed(&out).len(), is_paced(&out)), (1, true));
    window.daemon(&prompts(request + 2, None, &[150]));
    window.named(NamedKey::Escape, Modifiers::NONE);
    window.view.wake(Wake::Scrollbar, &mut Vec::new()); // the answer had scrolled
    wake(&mut window);
    let out = window.output();
    assert_eq!((listed(&out), is_paced(&out)), (vec![], false), "no bar");
}

/// A mark whose line went out of the history is not painted at the top of the bar.
#[test]
#[cfg_attr(miri, ignore = "tiny-skia, as the other paint tests")]
fn an_evicted_prompt_has_no_mark() {
    let mut window = Window::new(ferrum_proto::SEARCH_MINOR);
    let request = listed(&page_up(&mut window))[0].0;
    window.daemon(&prompts_from(200, request, None, &[150]));
    assert!(is_shown(&mut window));
    assert!(!has_mark(&mut window));
}

/// A new screen (a resize, a reflow, a program that comes back) keeps the bar of an open search.
#[test]
#[cfg_attr(miri, ignore = "tiny-skia, as the other paint tests")]
fn the_bar_comes_back_after_a_snapshot() {
    let mut window = Window::searching("a");
    let request = listed(&window.answer(FindOutcome::Complete, &[TOP + 1]))[0].0;
    window.daemon(&prompts(request, None, &[150]));
    assert!(is_shown(&mut window));
    window.view.wake(Wake::Marks, &mut Vec::new());
    let out = window.snapshot();
    let request = listed(&out)[0].0;
    window.daemon(&prompts(request, None, &[150]));
    assert!(is_shown(&mut window));
    assert!(has_mark(&mut window));
}

#[test]
#[cfg_attr(miri, ignore = "tiny-skia, as the other paint tests")]
fn the_search_shows_its_matches_on_the_bar() {
    let mut window = Window::searching("a");
    window.daemon(&prompts(0, None, &[])); // not asked for: ignored
    let out = window.answer(FindOutcome::Complete, &[TOP + 1, TOP + 2]);
    assert_eq!(listed(&out).len(), 1, "the bar appears with the matches");
    window.daemon(&history(400));
    let area = strip(&window);
    let marks = |window: &mut Window| {
        let yellow = window.view.theme.terminal.palette[3].pixel();
        let pixels = window.paint(0).0;
        let x = area.x + area.width - 1;
        (area.y..area.bottom()).filter(|y| pixels[(y * SIZE.0 + x) as usize] == yellow).count()
    };
    assert!(marks(&mut window) >= 2, "a mark of two pixels");
    window.named(NamedKey::Escape, Modifiers::NONE);
    window.view.wake(Wake::Scrollbar, &mut Vec::new());
    assert_eq!(marks(&mut window), 0);
}

#[test]
fn the_thumb_is_dragged_and_a_press_never_selects_text() {
    let mut window = Window::new(ferrum_proto::SEARCH_MINOR);
    page_up(&mut window);
    window.daemon(&history(400));
    let area = strip(&window);
    let top = Point::new(area.x + 1, area.y + 1);
    window.event(&UiEvent::PointerMoved(top));
    let out = click(&mut window, top, ButtonState::Pressed);
    assert!(!out.iter().any(|action| matches!(action, Action::Select { .. })));
    assert_eq!(window.offset(), 400, "the oldest line");
    window.event(&UiEvent::PointerMoved(Point::new(10, area.bottom() - 1)));
    assert_eq!(window.offset(), 0, "the drag goes on beside the bar");
    let below = Point::new(10, area.bottom() - 1);
    click(&mut window, below, ButtonState::Released);
    window.event(&UiEvent::PointerMoved(top));
    assert_eq!(window.offset(), 0, "released");
}

/// `docs/09` §5: the chip comes with output while the view is scrolled back; a click or its
/// shortcut returns to the live screen, and there the key is the program's.
#[test]
#[cfg_attr(miri, ignore = "tiny-skia, as the other paint tests")]
fn the_chip_brings_the_view_back() {
    let mut window = Window::new(ferrum_proto::SEARCH_MINOR);
    let is_input = |out: &[Action]| out.iter().any(|a| matches!(a, Action::Input { .. }));
    assert!(is_input(&window.key("m", CTRL_SHIFT)), "live: the program's key");
    let pane = window.view.terminal().unwrap().pane();
    let point = Point::new(pane.x + pane.width / 2, pane.bottom() - 16);
    page_up(&mut window);
    window.daemon(&history(400));
    let chip = |window: &mut Window| {
        window
            .paint(1)
            .1
            .iter()
            .any(|r| point.is_in(*r) && *r != pane && r.height < 40 && r.width < pane.width)
    };
    window.paint(1);
    assert!(!chip(&mut window), "no output yet");
    window.output();
    window.paint(1);
    assert!(chip(&mut window));
    window.event(&UiEvent::PointerMoved(point));
    click(&mut window, point, ButtonState::Pressed);
    click(&mut window, point, ButtonState::Released);
    assert_eq!(window.offset(), 0);
    window.paint(1);
    assert!(!chip(&mut window));

    page_up(&mut window);
    assert!(!is_input(&window.key("m", CTRL_SHIFT)));
    assert_eq!(window.offset(), 0);
}

#[test]
fn prompt_commands_ask_jump_and_say_when_there_is_none() {
    let mut window = Window::new(ferrum_proto::SEARCH_MINOR);
    let out = window.named(NamedKey::Up, CTRL_SHIFT);
    let (request, line) = listed(&out)[0];
    assert_eq!(line, TOP);
    let out = window.daemon(&prompts(request, Some(450), &[450]));
    assert!(out.contains(&Action::Scroll { session: SESSION, offset: 50 }), "{out:?}");
    // The bar appears with the jump and asks for its marks: the next press waits for that answer.
    let request = listed(&out)[0].0;
    assert_eq!(listed(&window.named(NamedKey::Up, CTRL_SHIFT)), []);
    window.daemon(&prompts(request, None, &[]));
    assert_eq!(window.view.notice.as_deref(), Some(crate::strings::NO_PROMPTS));

    let mut window = Window::new(ferrum_proto::SEARCH_MINOR - 1);
    let out = window.command(Command::PromptPrevious);
    assert_eq!(listed(&out), []);
    assert_eq!(window.view.notice.as_deref(), Some(crate::strings::PROMPTS_UNSUPPORTED));
}

/// An anchored view: output that scrolls the live screen keeps the lines on view.
#[test]
fn output_keeps_the_lines_on_view() {
    let mut window = Window::new(ferrum_proto::SEARCH_MINOR);
    page_up(&mut window);
    window.daemon(&history(400));
    let before = window.offset();
    let mut rows = RowBlock::new();
    let cols = window.view.terminal().unwrap().grid_size().unwrap().cols;
    let cell = CellRef { text: "x", width: CellWidth::Single, style: Style::default() };
    rows.push_row(0, cols, [cell]).unwrap();
    let DaemonMessage::Damage(mut frame) = damage(rows) else { return };
    frame.scroll_delta = 2;
    window.daemon(&DaemonMessage::ScreenTop { session_id: SESSION, numbering: 0, line: TOP + 2 });
    window.daemon(&DaemonMessage::Damage(frame));
    assert_eq!(window.offset(), before + 2);
}
