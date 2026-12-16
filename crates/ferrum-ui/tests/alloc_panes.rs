//! Splits allocate nothing per frame (`docs/03` §3 rule 8, `FR-UI-004`): with two panes attached
//! and their glyphs cached, frames where a click moves the focus between the panes (the focus
//! border, the cursors, the focus reports) and the refused-split shake's frames lay out and paint
//! without one allocation.
//! One test per binary: `dhat` profiles the process (`harness = false`, main thread).

#![allow(
    clippy::unwrap_used,
    clippy::indexing_slicing,
    reason = "test code: a failed expectation is a failed test"
)]

use std::time::Instant;

use ferrum_config::{Keybindings, Settings};
use ferrum_project::{Axis, Layout, SessionKey, Side};
use ferrum_proto::{
    Cursor, CursorShape, DaemonMessage, ProjectId, RowBlock, SessionId, Snapshot, TerminalModes,
    Text, Uuid,
};
use ferrum_render::font::{Family, Fonts};
use ferrum_render::{Glyphs, Rgb, Target};
use ferrum_ui::input::{Key, KeyEvent, Modifiers};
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
/// A window too small for a split: every split is refused with the shake.
const SMALL: (u32, u32) = (400, 300);

fn blocks() -> u64 {
    dhat::HeapStats::get().total_blocks
}

fn attach(view: &mut WindowView, session: u64, actions: &mut Vec<Action>) {
    let viewport = view.pane_view(SessionId(session)).unwrap().grid_size().unwrap();
    let mut rows = RowBlock::new();
    let cells = "$ cargo test".char_indices().map(|(at, _)| ferrum_proto::CellRef {
        text: &"$ cargo test"[at..=at],
        width: ferrum_proto::CellWidth::Single,
        style: ferrum_proto::Style::default(),
    });
    rows.push_row(0, viewport.cols, cells).unwrap();
    let cursor =
        Cursor { col: 12, row: 0, shape: CursorShape::Block, is_blinking: false, is_visible: true };
    let snapshot = DaemonMessage::Snapshot(Snapshot {
        session_id: SessionId(session),
        viewport,
        cursor,
        modes: TerminalModes::default(),
        title: Text::new(""),
        rows,
        has_more: false,
        history_rows: 0,
    });
    view.apply(&snapshot, actions).unwrap();
}

fn model(layout: Layout) -> Model {
    let sessions = (1..=3)
        .map(|id| SessionEntry {
            id: SessionId(id),
            name: format!("session {id}"),
            state: SessionState::Running,
            details: SessionDetails::default(),
            chips: SessionChips::default(),
        })
        .collect();
    let project = ProjectEntry {
        id: ProjectId(Uuid::from_u128(1)),
        name: "Helpdesk".into(),
        color: Rgb::new(232, 89, 12),
        icon: None,
        roots: vec!["/w".into()],
        sessions,
    };
    Model {
        projects: vec![project],
        shown: Some(ProjectId(Uuid::from_u128(1))),
        focused: Some(SessionId(1)),
        layout: Some(layout),
        is_connected: true,
        ..Model::default()
    }
}

fn view(size: (u32, u32), glyphs: &Glyphs, actions: &mut Vec<Action>) -> WindowView {
    let keymap = Keymap::new(Platform::Other, &Keybindings::default());
    let style = WindowStyle { platform: Platform::Other, titlebar: TitlebarStyle::Custom };
    let mut view =
        WindowView::new(style, &Settings::default(), Theme::ferrum_dark().unwrap(), keymap);
    view.handle(&UiEvent::Resized { size, scale_factor: 1.0 }, actions);
    let mut layout = Layout::Pane { session: SessionKey(1) };
    if size == SIZE {
        assert!(layout.split(SessionKey(1), SessionKey(2), Axis::Horizontal, Side::After));
    }
    view.set_model(model(layout));
    view.prepare(glyphs, actions).unwrap();
    view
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

/// One frame: the event, the layout, the paint.
fn frame(view: &mut WindowView, event: &UiEvent<'_>, paint: &mut Paint<'_, '_>) {
    paint.actions.clear();
    view.handle(event, paint.actions);
    view.prepare(paint.glyphs, paint.actions).unwrap();
    view.paint(paint.glyphs, paint.target, 1);
}

/// What a frame paints with.
struct Paint<'a, 'p> {
    glyphs: &'a mut Glyphs,
    target: &'a mut Target<'p>,
    actions: &'a mut Vec<Action>,
}

fn left_click(point: Point, state: ButtonState) -> UiEvent<'static> {
    UiEvent::Button(Click { button: PointerButton::Left, point, at: Instant::now() }, state)
}

/// Frames where a click moves the focus between the two panes.
fn clicks(view: &mut WindowView, paint: &mut Paint<'_, '_>) -> u64 {
    let terminal = view.layout().terminal;
    let left = Point::new(terminal.x + terminal.width / 4, terminal.y + 100);
    let right = Point::new(terminal.right() - terminal.width / 4, terminal.y + 100);
    measure(|index| {
        let at = if index % 2 == 0 { right } else { left };
        frame(view, &left_click(at, ButtonState::Pressed), paint);
        assert!(paint.actions.iter().any(|a| matches!(a, Action::FocusSession(_))));
        frame(view, &left_click(at, ButtonState::Released), paint);
    })
}

/// Frames of the refused-split shake in a window too small for a split.
fn shake(glyphs: &mut Glyphs) -> u64 {
    let mut actions = Vec::with_capacity(64);
    let mut view = view(SMALL, glyphs, &mut actions);
    let mut pixels = vec![0; (SMALL.0 * SMALL.1) as usize];
    let mut target = Target::new(&mut pixels, SMALL.0, SMALL.1).unwrap();
    view.paint(glyphs, &mut target, 0);
    let split = KeyEvent::press(Key::Char('d'), Modifiers::CTRL.with(Modifiers::SHIFT));
    let mut paint = Paint { glyphs, target: &mut target, actions: &mut actions };
    measure(|index| {
        if index % 3 == 0 {
            frame(&mut view, &UiEvent::Key(split), &mut paint);
            assert!(paint.actions.iter().any(|a| matches!(a, Action::Animate(_))));
        } else {
            paint.actions.clear();
            view.animate(paint.actions);
            view.prepare(paint.glyphs, paint.actions).unwrap();
            view.paint(paint.glyphs, paint.target, 1);
        }
    })
}

fn panes_allocate_nothing() {
    let _profiler = dhat::Profiler::builder().testing().build();
    let mut glyphs = Glyphs::new(Fonts::new(Family::Embedded, None).unwrap(), 3 << 20);
    let mut actions = Vec::with_capacity(64);
    let mut view = view(SIZE, &glyphs, &mut actions);
    attach(&mut view, 1, &mut actions);
    attach(&mut view, 2, &mut actions);
    let mut pixels = vec![0; (SIZE.0 * SIZE.1) as usize];
    let mut target = Target::new(&mut pixels, SIZE.0, SIZE.1).unwrap();
    view.prepare(&glyphs, &mut actions).unwrap();
    view.paint(&mut glyphs, &mut target, 0);
    let mut paint = Paint { glyphs: &mut glyphs, target: &mut target, actions: &mut actions };
    let focus = clicks(&mut view, &mut paint);
    let shake = shake(&mut glyphs);
    assert_eq!(focus, 0, "{focus} allocations in {FRAMES} frames of focus changes");
    assert_eq!(shake, 0, "{shake} allocations in {FRAMES} shake frames");
}

fn main() {
    ferrum_testkit::single_test::single_test("panes_allocate_nothing", panes_allocate_nothing);
}
