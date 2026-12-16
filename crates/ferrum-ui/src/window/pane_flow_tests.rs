//! The refused split in the window (`docs/09` §4, §10): the shake never erases text, shows
//! without padding and never runs with transitions off.

use ferrum_config::Settings;
use ferrum_proto::{
    CellRef, CellWidth, Cursor, CursorShape, DaemonMessage, RowBlock, SessionId, Snapshot, Style,
    TerminalModes, Text,
};
use ferrum_render::Target;

use super::pane_state::Refusal;
use super::pane_tests::{Pane, side_by_side};
use super::sidebar_tests::SIZE;
use super::*;
use crate::Command;
use crate::input::{KeyEvent, Modifiers};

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
