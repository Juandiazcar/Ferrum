//! Selecting allocates nothing per frame (`docs/03` §3 rule 8, `FR-TERM-014`): with a pane
//! attached and its glyphs cached, frames of a selection drag (the pointer moving between cells,
//! the `Select` actions, the daemon's `Selection` answer applied and the selected cells painted)
//! frames of the pointer moving over text with no link (the link lookup under it), and frames of
//! output on another row while the pointer rests on a link (the link looked for again and kept)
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
    CellRef, CellWidth, Cursor, CursorShape, DaemonMessage, Damage, Point as Cell, ProjectId,
    RowBlock, SelectionShape, SelectionSpan, SessionId, Snapshot, Style, TerminalModes, Text, Uuid,
};
use ferrum_render::font::{Family, Fonts};
use ferrum_render::{Glyphs, Rgb, Target};
use ferrum_ui::layout::{Platform, TitlebarStyle};
use ferrum_ui::model::{
    Model, ProjectEntry, SessionChips, SessionDetails, SessionEntry, SessionState,
};
use ferrum_ui::widgets::{Click, PointerButton};
use ferrum_ui::{Action, ButtonState, Keymap, Point, Theme, UiEvent, WindowStyle, WindowView};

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
/// The text of the row with a link.
const LINK_ROW: &str = "see https://example.test/a for more";
/// The row it is on.
const LINK_Y: u16 = 10;
const SESSION: SessionId = SessionId(1);

fn blocks() -> u64 {
    dhat::HeapStats::get().total_blocks
}

fn view(glyphs: &Glyphs, actions: &mut Vec<Action>) -> WindowView {
    let keymap = Keymap::new(Platform::Other, &Keybindings::default());
    let style = WindowStyle { platform: Platform::Other, titlebar: TitlebarStyle::Custom };
    let mut view =
        WindowView::new(style, &Settings::default(), Theme::ferrum_dark().unwrap(), keymap);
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
        let text = if y == LINK_Y { LINK_ROW } else { TEXT };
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
    let target = Some("https://example.test/a");
    assert_eq!(view.terminal().unwrap().hovered_target(), target);
    let resting = measure(|index| {
        let tick = &ticks[usize::try_from(index % 2).unwrap()];
        frame(&mut view, &UiEvent::PointerMoved(at(8, u32::from(LINK_Y))), Some(tick), &mut paint);
    });
    assert_eq!(view.terminal().unwrap().hovered_target(), target, "kept through the output");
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
