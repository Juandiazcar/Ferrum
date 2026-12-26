//! Splits in the window, the flows around the gestures (`docs/09` §1, §4, §10): the shake never
//! erases text, shows without padding and never runs with transitions off, a cancelled drag drops
//! nothing, a drag is not a click, the divider's hover look is not shown under an overlay, a pane moves
//! beside a neighbour from the keyboard, a held resize key stores once.

use std::time::{Duration, Instant};

use ferrum_config::Settings;
use ferrum_proto::{
    CellRef, CellWidth, Cursor, CursorShape, DaemonMessage, RowBlock, SessionId, Snapshot, Style,
    TerminalModes, Text,
};
use ferrum_render::Target;

use super::pane_state::Refusal;
use super::pane_tests::{Pane, press, saved, side_by_side};
use super::sidebar_tests::{SIZE, row_center};
use super::*;
use crate::input::{KeyEvent, KeyState, Modifiers};
use crate::widgets::sidebar::SidebarRow;
use crate::{Command, Direction, Placement};

fn snapshot(session: u64, viewport: ferrum_proto::Viewport) -> DaemonMessage {
    let mut rows = RowBlock::new();
    let text = "$ cargo build --release";
    let cells = text.char_indices().map(|(at, _)| CellRef {
        text: &text[at..=at],
        width: CellWidth::Single,
        style: Style::default(),
    });
    for y in 0..viewport.rows {
        rows.push_row(y, viewport.cols, cells.clone()).unwrap();
    }
    let cursor =
        Cursor { col: 0, row: 0, shape: CursorShape::Block, is_blinking: false, is_visible: true };
    DaemonMessage::Snapshot(Snapshot {
        session_id: SessionId(session),
        viewport,
        cursor,
        modes: TerminalModes::default(),
        title: Text::new(""),
        rows,
        has_more: false,
        history_rows: 0,
    })
}

/// Pixels of the focused pane's grid that are not the background.
fn text_pixels(pane: &Pane, pixels: &[u32]) -> usize {
    let (_, cell) = pane.view.pane_state.laid_out.unwrap();
    let frame = pane.frame(1).rect;
    let edge = cell.border + cell.padding.0;
    let grid = crate::geometry::inset(frame, edge, cell.border + cell.padding.1);
    let background = pane.view.theme.terminal.background.pixel();
    (grid.y..grid.bottom())
        .flat_map(|y| (grid.x..grid.right()).map(move |x| (y * SIZE.0 + x) as usize))
        .filter(|&at| pixels[at] != background)
        .count()
}

#[test]
#[cfg_attr(
    miri,
    ignore = "tiny-skia 0.12 picks its tail stages by comparing function pointers (RasterPipelineBuilder::compile), which Miri gives distinct addresses, so its 16-pixel stages panic past the tile (pipeline/mod.rs:205): a Miri limitation, not UB here; native runs on the three OS cover it"
)]
fn the_shake_moves_the_border_only_and_never_erases_the_text() {
    let mut pane = Pane::new(SIZE, Some(side_by_side()));
    let viewport = pane.view.terminal().unwrap().grid_size().unwrap();
    pane.view.apply(&snapshot(1, viewport), &mut Vec::new()).unwrap();
    let mut pixels = vec![0; (SIZE.0 * SIZE.1) as usize];
    let mut out = Vec::new();
    pane.view.prepare(&pane.glyphs, &mut out).unwrap();
    {
        let mut target = Target::new(&mut pixels, SIZE.0, SIZE.1).unwrap();
        pane.view.paint(&mut pane.glyphs, &mut target, 0);
    }
    let before = text_pixels(&pane, &pixels);
    assert!(before > 0);
    pane.view.pane_state.refusal = Some(Refusal::Shaking(0));
    for _ in 0..=u32::from(pane_events::SHAKE_STEPS) {
        {
            let mut target = Target::new(&mut pixels, SIZE.0, SIZE.1).unwrap();
            pane.view.paint(&mut pane.glyphs, &mut target, 1);
        }
        assert_eq!(text_pixels(&pane, &pixels), before, "the rows stay painted");
        pane.view.animate(&mut out);
    }
}

/// The colour of the focused pane's left border at mid-height.
fn left_border(pane: &Pane, pixels: &[u32]) -> u32 {
    let frame = pane.frame(1).rect;
    pixels[((frame.y + frame.height / 2) * SIZE.0 + frame.x) as usize]
}

#[test]
#[cfg_attr(
    miri,
    ignore = "tiny-skia 0.12 picks its tail stages by comparing function pointers (RasterPipelineBuilder::compile), which Miri gives distinct addresses, so its 16-pixel stages panic past the tile (pipeline/mod.rs:205): a Miri limitation, not UB here; native runs on the three OS cover it"
)]
fn without_padding_the_shake_shows_on_the_border_and_the_text_stays() {
    let mut settings = Settings::default();
    settings.appearance.padding_x = ferrum_config::PaddingX::new(0).unwrap();
    let mut pane = Pane::with(&settings, SIZE, Some(side_by_side()));
    let viewport = pane.view.terminal().unwrap().grid_size().unwrap();
    pane.view.apply(&snapshot(1, viewport), &mut Vec::new()).unwrap();
    let mut pixels = vec![0; (SIZE.0 * SIZE.1) as usize];
    let mut out = Vec::new();
    pane.view.prepare(&pane.glyphs, &mut out).unwrap();
    let mut paint = |pane: &mut Pane, age| {
        let mut target = Target::new(&mut pixels, SIZE.0, SIZE.1).unwrap();
        pane.view.paint(&mut pane.glyphs, &mut target, age);
        (left_border(pane, &pixels), text_pixels(pane, &pixels))
    };
    let (rest, text) = paint(&mut pane, 0);
    assert_eq!(rest, pane.view.theme.chrome.accent.pixel());
    pane.view.pane_state.refusal = Some(Refusal::Shaking(0));
    let (shaking, during) = paint(&mut pane, 1);
    assert_eq!(shaking, pane.view.theme.chrome.danger.pixel(), "the border shows it");
    assert_eq!(during, text, "never over the text");
}

#[test]
fn with_transitions_off_a_refused_split_is_marked_until_the_next_input_without_a_timer() {
    for (animations, reduced_motion) in [(false, false), (true, true)] {
        let mut settings = Settings::default();
        settings.appearance.animations = animations;
        settings.appearance.reduced_motion = reduced_motion;
        let mut small = Pane::with(&settings, (400, 300), None);
        let out = small.command(Command::SplitRight);
        assert!(out.iter().all(|a| !matches!(a, Action::Animate(_))), "no timed effect");
        assert_eq!(small.view.pane_state.refusal, Some(Refusal::Marked));
        let _typed = small.event(&UiEvent::Key(KeyEvent::typed("a", Modifiers::NONE)));
        assert_eq!(small.view.pane_state.refusal, None, "the next key ends it");
    }
}

#[test]
fn an_overlay_opened_during_a_drag_over_a_pane_drops_nothing() {
    let mut pane = Pane::new(SIZE, Some(side_by_side()));
    let item = row_center(&pane.view, SidebarRow::Session(0, 2));
    let now = Instant::now();
    let _pressed = pane.button(item, ButtonState::Pressed, now);
    let right = pane.frame(2).rect;
    let edge = Point::new(right.right() - 5, right.y + right.height / 2);
    let _moved = pane.event(&UiEvent::PointerMoved(edge));
    assert!(pane.view.pane_state.drop.is_some());
    let _switch = pane.command(Command::QuickSwitch);
    assert_eq!(pane.view.pane_state.drop, None, "the drop zone goes with the drag");
    let out = pane.button(edge, ButtonState::Released, now);
    assert!(out.iter().all(|a| !matches!(a, Action::PlacePane { .. })), "{out:?}");
}

/// A session of another project cannot come to a pane of a project that has the most sessions;
/// one of its own still can.
#[test]
fn a_pane_of_a_full_project_takes_only_its_own_sessions() {
    let mut pane = Pane::new(SIZE, Some(side_by_side()));
    pane.view.set_protocol_minor(ferrum_proto::SETTINGS_MINOR);
    let mut model = pane.view.model().clone();
    let count = u16::try_from(model.projects[0].sessions.len()).unwrap();
    pane.view.settings.limits.max_sessions = ferrum_config::MaxSessions::new(count).unwrap();
    let mut other = model.projects[0].clone();
    other.id = ferrum_proto::ProjectId(ferrum_proto::Uuid::from_u128(2));
    other.sessions.truncate(1);
    other.sessions[0].id = SessionId(90);
    model.projects.push(other);
    pane.view.set_model(model);
    let right = pane.frame(2).rect;
    let edge = Point::new(right.right() - 5, right.y + right.height / 2);
    let now = Instant::now();
    for (row, is_placed) in [(SidebarRow::Session(1, 0), false), (SidebarRow::Session(0, 2), true)]
    {
        let item = row_center(&pane.view, row);
        let _pressed = pane.button(item, ButtonState::Pressed, now);
        let _moved = pane.event(&UiEvent::PointerMoved(edge));
        let out = pane.button(edge, ButtonState::Released, now);
        let has_place = out.iter().any(|a| matches!(a, Action::PlacePane { .. }));
        assert_eq!((has_place, pane.view.notice().is_none()), (is_placed, is_placed), "{row:?}");
    }
}

#[test]
fn a_drag_then_a_click_is_not_a_double_click() {
    let mut pane = Pane::new(SIZE, Some(side_by_side()));
    let start = pane.divider();
    let now = Instant::now();
    let _pressed = pane.button(start, ButtonState::Pressed, now);
    let moved = Point::new(start.x - 100, start.y);
    let _moved = pane.event(&UiEvent::PointerMoved(moved));
    let out = pane.button(moved, ButtonState::Released, now);
    pane.echo(&out);
    let ratio = pane.view.model().layout.as_ref().and_then(|l| l.ratio(0));
    let at = pane.divider();
    let click = now + Duration::from_millis(100);
    let _pressed = pane.button(at, ButtonState::Pressed, click);
    let out = pane.button(at, ButtonState::Released, click);
    assert_eq!(saved(&out), None, "a click after a drag equalizes nothing");
    assert_eq!(pane.view.panes.tree().and_then(|l| l.ratio(0)), ratio);
    let second = click + Duration::from_millis(100);
    let _pressed = pane.button(at, ButtonState::Pressed, second);
    let out = pane.button(at, ButtonState::Released, second);
    assert_eq!(saved(&out).and_then(|l| l.ratio(0)), Some(500), "two clicks equalize");
}

#[test]
fn a_divider_under_an_overlay_shows_no_hover() {
    let mut pane = Pane::new(SIZE, Some(side_by_side()));
    let _switch = pane.command(Command::QuickSwitch);
    let _moved = pane.event(&UiEvent::PointerMoved(pane.divider()));
    assert_eq!(pane.view.pane_state.hot_divider, None);
}

#[test]
fn a_pane_moves_beside_a_neighbour_from_the_keyboard() {
    let mut pane = Pane::new(SIZE, Some(side_by_side()));
    let out = pane.command(Command::MovePane(Direction::Right));
    let place = Action::PlacePane {
        session: SessionId(1),
        target: SessionId(2),
        placement: Placement::Beside(Direction::Right),
    };
    assert!(out.contains(&place), "Ctrl+Shift+L: {out:?}");
    let out = pane.command(Command::MovePane(Direction::Left));
    assert!(out.iter().all(|a| !matches!(a, Action::PlacePane { .. })), "no pane that way");
}

#[test]
fn a_held_resize_key_stores_once_when_let_go() {
    let mut pane = Pane::new(SIZE, Some(side_by_side()));
    let key = press(Command::ResizePane(Direction::Right));
    let repeat = KeyEvent { state: KeyState::Repeated, ..key };
    let mut saves = 0;
    for event in [key, repeat, repeat, repeat] {
        saves += usize::from(saved(&pane.event(&UiEvent::Key(event))).is_some());
    }
    assert_eq!(saves, 0);
    let out = pane.event(&UiEvent::Key(KeyEvent { state: KeyState::Released, ..key }));
    assert!(saved(&out).and_then(|l| l.ratio(0)).is_some_and(|r| r > 500));
}
