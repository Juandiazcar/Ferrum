//! Selecting allocates nothing per frame (`docs/03` §3 rule 8, `FR-TERM-014`): with a pane
//! attached and its glyphs cached, frames of a selection drag (the pointer moving between cells,
//! the `Select` actions, the daemon's `Selection` answer applied and the selected cells painted),
//! frames of the pointer moving over text with no link (the link lookup under it), frames of
//! output on another row while the pointer rests on a link (the link looked for again and kept),
//! frames of the pointer moving along a link, on one row and over its two rows, frames with a link
//! picked by keyboard (*Open link*; the link goes over two rows), and frames of output, scrolling and the
//! pointer on the scrollbar while a search is open (the bar, the matches on view and on the
//! scrollbar, the prompt marks and the *Scroll to bottom* chip, `docs/09` §5)
//! lay out and paint without one allocation. One test per binary: `dhat` profiles the process
//! (`harness = false`, main thread).

#![allow(
    clippy::unwrap_used,
    clippy::indexing_slicing,
    reason = "test code: a failed expectation is a failed test"
)]

use std::time::Instant;

use ferrum_config::{Keybindings, Settings};
use ferrum_proto::{
    CellRef, CellWidth, Cursor, CursorShape, DaemonMessage, Damage, FindOutcome, List,
    Point as Cell, ProjectId, RowBlock, SEARCH_MINOR, SelectionShape, SelectionSpan, SessionId,
    Snapshot, StableMatch, Style, TerminalModes, Text, Uuid,
};
use ferrum_render::font::{Family, Fonts};
use ferrum_render::{Glyphs, Rgb, Target};
use ferrum_ui::input::{KeyEvent, Modifiers};
use ferrum_ui::layout::{Platform, TitlebarStyle};
use ferrum_ui::model::{
    Model, ProjectEntry, SessionChips, SessionDetails, SessionEntry, SessionState,
};
use ferrum_ui::terminal::WindowFocus;
use ferrum_ui::widgets::{Click, PointerButton};
use ferrum_ui::{
    Action, ButtonState, Keymap, Point, Theme, UiEvent, WheelDelta, WindowStyle, WindowView,
};

#[cfg(not(miri))] // dhat is not supported under Miri
#[global_allocator]
static ALLOC: dhat::Alloc = dhat::Alloc;

/// The reference window (`docs/03` §1).
const SIZE: (u32, u32) = (1440, 900);
/// Frames measured per gesture.
const FRAMES: u32 = 100;
/// Frames before measuring: every glyph cached, every buffer at its working size.
const WARM_UP: u32 = 8;
/// The text of every row.
const TEXT: &str = "fn main() { println!(\"selected text\"); } // no link here";
/// The text of the rows with a link, which is soft-wrapped at the last column: what is before the
/// cut (a character repeated to the end of the row) and after it.
const LINK_ROWS: (&str, &str) = ("see https://example.test/a", "/b for more");
/// The first of them.
const LINK_Y: u16 = 10;
const SESSION: SessionId = SessionId(1);
/// Lines above the screen in the search frames.
const HISTORY: u64 = 10_000;

fn blocks() -> u64 {
    dhat::HeapStats::get().total_blocks
}

fn view(glyphs: &Glyphs, actions: &mut Vec<Action>) -> WindowView {
    let keymap = Keymap::new(Platform::Other, &Keybindings::default());
    let style = WindowStyle { platform: Platform::Other, titlebar: TitlebarStyle::Custom };
    let mut view =
        WindowView::new(style, &Settings::default(), Theme::ferrum_dark().unwrap(), keymap);
    view.set_protocol_minor(SEARCH_MINOR);
    view.handle(&UiEvent::Resized { size: SIZE, scale_factor: 1.0 }, actions);
    let session = SessionEntry {
        id: SESSION,
        name: "session".into(),
        state: SessionState::Running,
        details: SessionDetails::default(),
        chips: SessionChips::default(),
    };
    let project = ProjectEntry {
        id: ProjectId(Uuid::from_u128(1)),
        name: "Helpdesk".into(),
        color: Rgb::new(232, 89, 12),
        icon: None,
        roots: vec!["/w".into()],
        sessions: vec![session],
    };
    view.set_model(Model {
        projects: vec![project],
        shown: Some(ProjectId(Uuid::from_u128(1))),
        focused: Some(SESSION),
        is_connected: true,
        ..Model::default()
    });
    view.prepare(glyphs, actions).unwrap();
    let viewport = view.terminal().unwrap().grid_size().unwrap();
    let mut rows = RowBlock::new();
    for y in 0..viewport.rows {
        if y == LINK_Y {
            rows.push_wrapped_row(y, viewport.cols, cells(&link_row(viewport.cols))).unwrap();
            continue;
        }
        let text = if y == LINK_Y + 1 { LINK_ROWS.1 } else { TEXT };
        rows.push_row(y, viewport.cols, cells(text)).unwrap();
    }
    let snapshot = DaemonMessage::Snapshot(Snapshot {
        session_id: SESSION,
        viewport,
        cursor: CURSOR,
        modes: TerminalModes::default(),
        title: Text::new(""),
        rows,
        has_more: false,
        history_rows: 0,
    });
    view.apply(&screen_top(0), actions).unwrap();
    view.apply(&snapshot, actions).unwrap();
    view
}

const CURSOR: Cursor =
    Cursor { col: 0, row: 0, shape: CursorShape::Block, is_blinking: false, is_visible: true };

fn cells(text: &str) -> impl Iterator<Item = CellRef<'_>> {
    text.char_indices().map(|(at, ch)| CellRef {
        text: &text[at..at + ch.len_utf8()],
        width: CellWidth::Single,
        style: Style::default(),
    })
}

/// The first row of the link, `cols` columns long.
fn link_row(cols: u16) -> String {
    format!("{:a<1$}", LINK_ROWS.0, usize::from(cols))
}

/// The number of the top row, sent before the frame it belongs to.
fn screen_top(line: u64) -> DaemonMessage {
    DaemonMessage::ScreenTop { session_id: SESSION, numbering: 0, line }
}

/// Output that rewrites row 0 with `text`.
fn output(cols: u16, text: &str) -> DaemonMessage {
    let mut rows = RowBlock::new();
    rows.push_row(0, cols, cells(text)).unwrap();
    DaemonMessage::Damage(Damage {
        session_id: SESSION,
        rows,
        cursor: CURSOR,
        scroll_delta: 0,
        modes: None,
        has_more: false,
    })
}

/// Runs `frame` for warm-up plus measured frames; the blocks allocated while measuring.
fn measure(mut frame: impl FnMut(u32)) -> u64 {
    for index in 0..WARM_UP {
        frame(index);
    }
    let before = blocks();
    for index in 0..FRAMES {
        frame(index);
    }
    blocks() - before
}

/// What a frame paints with.
struct Paint<'a, 'p> {
    glyphs: &'a mut Glyphs,
    target: &'a mut Target<'p>,
    actions: &'a mut Vec<Action>,
}

/// One frame: the event, the daemon's answer, the layout, the paint.
fn frame(
    view: &mut WindowView,
    event: &UiEvent<'_>,
    answer: Option<&DaemonMessage>,
    paint: &mut Paint<'_, '_>,
) {
    paint.actions.clear();
    view.handle(event, paint.actions);
    if let Some(answer) = answer {
        view.apply(answer, paint.actions).unwrap();
    }
    view.prepare(paint.glyphs, paint.actions).unwrap();
    view.paint(paint.glyphs, paint.target, 1);
}

fn span(end: Cell) -> DaemonMessage {
    let start = Cell { line: 1, col: 2 };
    let span = SelectionSpan { start, end, shape: SelectionShape::Linear };
    DaemonMessage::Selection { session_id: SESSION, span: Some(span) }
}

/// The pointer moves cell by cell along the link's first row, which ends at column `last`, and
/// between its two rows.
fn along_a_link(
    view: &mut WindowView,
    at: impl Fn(u32, u32) -> Point,
    last: u32,
    paint: &mut Paint<'_, '_>,
) {
    let y = u32::from(LINK_Y);
    let along = measure(|index| {
        let cell = at(8 + index % (last - 8), y);
        frame(view, &UiEvent::PointerMoved(cell), None, paint);
    });
    let across = measure(|index| {
        let cell = if index % 2 == 0 { at(last - index % 9, y) } else { at(index % 2, y + 1) };
        frame(view, &UiEvent::PointerMoved(cell), None, paint);
    });
    assert_eq!(along, 0, "{along} allocations in {FRAMES} frames of the pointer along a link");
    assert_eq!(across, 0, "{across} allocations in {FRAMES} frames over the rows of a link");
}

/// Opens the search with matches and prompts all over the history.
fn open_search(view: &mut WindowView, paint: &mut Paint<'_, '_>) {
    let chord = Modifiers::CTRL.with(Modifiers::SHIFT);
    frame(view, &UiEvent::Key(KeyEvent::typed("F", chord)), None, paint);
    frame(view, &UiEvent::Key(KeyEvent::typed("n", Modifiers::NONE)), None, paint);
    let found = |line| StableMatch { line, col: 3, end_line: line, end_col: 7 };
    let matches = DaemonMessage::Matches {
        session_id: SESSION,
        request: 1,
        numbering: 0,
        outcome: FindOutcome::Truncated,
        matches: List::new((HISTORY - 1000..HISTORY + 24).map(found).collect()).unwrap(),
    };
    view.apply(&screen_top(HISTORY), paint.actions).unwrap();
    let cols = view.terminal().unwrap().grid_size().unwrap().cols;
    view.apply(&output(cols, "output"), paint.actions).unwrap();
    frame(view, &UiEvent::Focus(WindowFocus::Focused), Some(&matches), paint);
    let request = paint.actions.iter().find_map(|action| match action {
        Action::ListPrompts { request, .. } => Some(*request),
        _ => None,
    });
    let prompts = DaemonMessage::Prompts {
        session_id: SESSION,
        request: request.unwrap(),
        numbering: 0,
        first_line: 0,
        previous: None,
        next: None,
        lines: List::new((0..HISTORY).step_by(20).collect()).unwrap(),
    };
    frame(view, &UiEvent::Focus(WindowFocus::Focused), Some(&prompts), paint);
}

/// Frames with everything a search draws over the pane: output, the wheel, the scrollbar.
fn measure_search(view: &mut WindowView, paint: &mut Paint<'_, '_>) -> u64 {
    open_search(view, paint);
    let cols = view.terminal().unwrap().grid_size().unwrap().cols;
    let ticks = [output(cols, "12:00:01"), output(cols, "12:00:02")];
    let pane = view.terminal().unwrap().pane();
    let on_bar = Point::new(pane.right() - 2, pane.y + pane.height / 2);
    let on_text = Point::new(pane.x + pane.width / 2, pane.y + pane.height / 2);
    measure(|index| {
        let is_even = index % 2 == 0;
        let tick = &ticks[usize::from(is_even)];
        let up = if is_even { 1.0 } else { -0.4 };
        frame(view, &UiEvent::PointerMoved(on_text), Some(tick), paint);
        frame(view, &UiEvent::Wheel(WheelDelta::Lines(up)), None, paint);
        assert!(paint.actions.iter().any(|a| matches!(a, Action::Wake(..))), "it scrolled");
        frame(view, &UiEvent::PointerMoved(on_bar), None, paint);
    })
}

fn selecting_allocates_nothing() {
    let _profiler = dhat::Profiler::builder().testing().build();
    let mut glyphs = Glyphs::new(Fonts::new(Family::Embedded, None).unwrap(), 3 << 20);
    let mut actions = Vec::with_capacity(64);
    let mut view = view(&glyphs, &mut actions);
    let mut pixels = vec![0; (SIZE.0 * SIZE.1) as usize];
    let mut target = Target::new(&mut pixels, SIZE.0, SIZE.1).unwrap();
    view.prepare(&glyphs, &mut actions).unwrap();
    view.paint(&mut glyphs, &mut target, 0);
    let cell = view.ime_area().unwrap(); // the cursor at column 0, row 0
    let at = |col: u32, row: u32| {
        Point::new(cell.x + col * cell.width + 1, cell.y + row * cell.height + 1)
    };
    let mut paint = Paint { glyphs: &mut glyphs, target: &mut target, actions: &mut actions };
    let press = Click { button: PointerButton::Left, point: at(2, 1), at: Instant::now() };
    frame(&mut view, &UiEvent::Button(press, ButtonState::Pressed), None, &mut paint);
    let drag = measure(|index| {
        let (col, row) = if index % 2 == 0 { (30, 8) } else { (12, 4) };
        let answer =
            span(Cell { line: i32::try_from(row).unwrap(), col: u16::try_from(col).unwrap() });
        frame(&mut view, &UiEvent::PointerMoved(at(col, row)), Some(&answer), &mut paint);
        assert!(paint.actions.iter().any(|a| matches!(a, Action::Select { .. })));
    });
    let release = Click { button: PointerButton::Left, point: at(12, 4), at: Instant::now() };
    frame(&mut view, &UiEvent::Button(release, ButtonState::Released), None, &mut paint);
    let hover = measure(|index| {
        let col = if index % 2 == 0 { 5 } else { 40 };
        frame(&mut view, &UiEvent::PointerMoved(at(col, 6)), None, &mut paint);
    });
    let cols = view.terminal().unwrap().grid_size().unwrap().cols;
    let ticks = [output(cols, "12:00:01"), output(cols, "12:00:02")];
    frame(&mut view, &UiEvent::PointerMoved(at(8, u32::from(LINK_Y))), None, &mut paint);
    let target = format!("{}/b", &link_row(cols)["see ".len()..]);
    let target = Some(target.as_str());
    assert_eq!(view.terminal().unwrap().hovered_target(), target);
    along_a_link(&mut view, at, u32::from(cols) - 1, &mut paint);
    assert_eq!(view.terminal().unwrap().hovered_target(), target, "the same link all along");
    let resting = measure(|index| {
        let tick = &ticks[usize::try_from(index % 2).unwrap()];
        view.apply(&screen_top(u64::from(index)), paint.actions).unwrap();
        frame(&mut view, &UiEvent::PointerMoved(at(8, u32::from(LINK_Y))), Some(tick), &mut paint);
    });
    assert_eq!(view.terminal().unwrap().hovered_target(), target, "kept through the output");
    let chord = Modifiers::CTRL.with(Modifiers::SHIFT);
    frame(&mut view, &UiEvent::Key(KeyEvent::typed("Y", chord)), None, &mut paint);
    let picked = measure(|index| {
        let col = if index % 2 == 0 { 5 } else { 40 };
        frame(&mut view, &UiEvent::PointerMoved(at(col, 6)), None, &mut paint);
    });
    assert_eq!(view.terminal().unwrap().picked_target(), target, "still picked");
    let search = measure_search(&mut view, &mut paint);
    assert_eq!(search, 0, "{search} allocations in {FRAMES} rounds with a search open");
    assert_eq!(picked, 0, "{picked} allocations in {FRAMES} frames with a link picked");
    assert_eq!(resting, 0, "{resting} allocations in {FRAMES} frames of output under a link");
    assert_eq!(drag, 0, "{drag} allocations in {FRAMES} selection-drag frames");
    assert_eq!(hover, 0, "{hover} allocations in {FRAMES} frames of the pointer over text");
}

fn main() {
    ferrum_testkit::single_test::single_test(
        "selecting_allocates_nothing",
        selecting_allocates_nothing,
    );
}
