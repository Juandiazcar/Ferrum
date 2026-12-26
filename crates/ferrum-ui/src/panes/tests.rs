//! The panes' lifetime without a window (`docs/08` §2, UI logic): attach, routing, detach,
//! focus.

use ferrum_project::{Axis, Layout, SessionKey, Side};
use ferrum_proto::{Cursor, CursorShape, RowBlock, Snapshot, TerminalModes, Text, Viewport};
use ferrum_render::font::{Family, FontSpec, Fonts};

use super::*;
use crate::terminal::BoldIsBright;
use crate::theme::Theme;

pub(super) const AREA: Rect = Rect::new(100, 50, 1001, 601);
pub(super) const SIZES: Sizes = Sizes { line: 1, least: (100, 60) };

/// 1 | (2 over 3), each split in half.
pub(super) fn three() -> Layout {
    let mut layout = Layout::Pane { session: SessionKey(1) };
    assert!(layout.split(SessionKey(1), SessionKey(2), Axis::Horizontal, Side::After));
    assert!(layout.split(SessionKey(2), SessionKey(3), Axis::Vertical, Side::After));
    layout
}

pub(super) fn panes() -> Panes {
    let theme = Theme::ferrum_dark().unwrap();
    Panes::new(Resolver::new(theme.terminal, BoldIsBright::Off), KittyKeyboard::Disabled)
}

pub(super) fn cell() -> CellLayout {
    let fonts = Fonts::new(Family::Embedded, None).unwrap();
    let spec =
        FontSpec { size_px: 13.0, scale_factor: 1.0, line_height: 1.0, letter_spacing_px: 0.0 };
    CellLayout { metrics: fonts.cell_metrics(&spec).unwrap(), padding: (0, 0), border: 1 }
}

fn snapshot(session: u64, viewport: Viewport) -> DaemonMessage {
    DaemonMessage::Snapshot(Snapshot {
        session_id: SessionId(session),
        viewport,
        cursor: Cursor {
            col: 0,
            row: 0,
            shape: CursorShape::Block,
            is_blinking: false,
            is_visible: true,
        },
        modes: TerminalModes::default(),
        title: Text::new(""),
        rows: RowBlock::new(),
        has_more: false,
        history_rows: 0,
    })
}

#[test]
fn panes_attach_once_sized_route_messages_and_detach_when_they_go() {
    let mut panes = panes();
    let mut out = Vec::new();
    panes.show(Some(&three()), Some(SessionId(1)));
    assert!(panes.lay_out(AREA, SIZES, cell(), &mut out));
    let attached: Vec<_> = out
        .iter()
        .filter_map(|a| match a {
            Action::AttachSession { session, viewport } => Some((session.0, *viewport)),
            _ => None,
        })
        .collect();
    // The pane inside its 1 px border: 498 × 599 px.
    let metrics = cell().metrics;
    let cols = u16::try_from(498 / metrics.width).unwrap();
    let rows = u16::try_from(599 / metrics.height).unwrap();
    assert_eq!(attached[0], (1, Viewport { cols, rows }));
    assert_eq!(attached.iter().map(|a| a.0).collect::<Vec<_>>(), [1, 2, 3]);
    out.clear();
    assert!(!panes.lay_out(AREA, SIZES, cell(), &mut out), "nothing moved");
    assert!(out.is_empty(), "attached once");
    let size = panes.view(SessionId(2)).unwrap().grid_size().unwrap();
    assert!(panes.apply(&snapshot(2, size), &mut out).unwrap());
    assert_eq!(panes.view(SessionId(2)).unwrap().session(), Some(SessionId(2)));
    assert_eq!(panes.view(SessionId(1)).unwrap().session(), None, "routed to its pane only");
    assert!(!panes.apply(&snapshot(9, size), &mut out).unwrap(), "no pane shows 9");
    let two = three().without(SessionKey(3)).unwrap();
    panes.show(Some(&two), Some(SessionId(1)));
    assert!(panes.lay_out(AREA, SIZES, cell(), &mut out));
    assert!(out.contains(&Action::DetachSession(SessionId(3))));
    assert!(panes.view(SessionId(3)).is_none());
}

/// The windows of two Ferrums on one session: its size is that of the one used last, and neither
/// answers the other's.
#[test]
fn a_session_resized_by_another_window_is_claimed_with_the_keyboard_only() {
    let mut panes = panes();
    let mut out = Vec::new();
    let session = SessionId(1);
    panes.show(None, Some(session));
    panes.lay_out(AREA, SIZES, cell(), &mut out);
    let own = panes.view(session).unwrap().grid_size().unwrap();
    assert!(panes.apply(&snapshot(1, own), &mut out).unwrap());
    panes.lay_out(AREA, SIZES, cell(), &mut out);
    out.clear();

    let other = Viewport { cols: own.cols / 2, ..own };
    assert!(panes.apply(&snapshot(1, other), &mut out).unwrap());
    panes.lay_out(AREA, SIZES, cell(), &mut out);
    assert_eq!(out, [], "the other window keeps its size");

    panes.sync_focus(Some(session), WindowFocus::Focused, &mut out);
    let claim = Action::ResizeSession { session, viewport: own };
    for _ in 0..2 {
        panes.lay_out(AREA, SIZES, cell(), &mut out);
        assert_eq!(out, std::slice::from_ref(&claim), "once");
    }
    assert!(panes.apply(&snapshot(1, own), &mut out).unwrap());
    panes.lay_out(AREA, SIZES, cell(), &mut out);
    assert_eq!(out, [claim]);
}

/// The pane of session 1 as the only one of a window with the keyboard or without it, attached and
/// with its first screen; and its size.
fn shown(window: WindowFocus) -> (Panes, Viewport) {
    let mut panes = panes();
    let mut out = Vec::new();
    let session = SessionId(1);
    panes.show(None, Some(session));
    panes.sync_focus(Some(session), window, &mut out);
    panes.lay_out(AREA, SIZES, cell(), &mut out);
    let own = panes.view(session).unwrap().grid_size().unwrap();
    let attach = Action::AttachSession { session, viewport: own };
    let claim = Action::ResizeSession { session, viewport: own };
    let expected = if window == WindowFocus::Focused { vec![attach, claim] } else { vec![attach] };
    assert_eq!(out, expected, "the keyboard claims the size, nothing else does");
    panes.apply(&snapshot(1, own), &mut out).unwrap();
    (panes, own)
}

/// What a layout of `width` px tells the daemon.
fn told(panes: &mut Panes, width: u32) -> Vec<Viewport> {
    let mut out = Vec::new();
    panes.lay_out(Rect { width, ..AREA }, SIZES, cell(), &mut out);
    let size = |action: &Action| match action {
        Action::ResizeSession { viewport, .. } | Action::AttachSession { viewport, .. } => {
            Some(*viewport)
        }
        _ => None,
    };
    out.iter().filter_map(size).collect()
}

/// A pane that changes its size and has it again before the daemon answered, the keyboard coming in
/// between: the last size told is its own.
#[test]
fn a_size_that_came_back_beside_the_keyboard_is_told() {
    let (mut panes, own) = shown(WindowFocus::Unfocused);
    let narrow = told(&mut panes, 600)[0];
    assert_ne!(narrow, own);
    panes.sync_focus(Some(SessionId(1)), WindowFocus::Focused, &mut Vec::new());
    assert_eq!(told(&mut panes, AREA.width), [own, own], "the size, then the claim of it");
    assert_eq!(told(&mut panes, AREA.width), [], "once");
    // Both in one layout, or the claim would be taken for a size that changed.
    panes.sync_focus(Some(SessionId(1)), WindowFocus::Unfocused, &mut Vec::new());
    panes.sync_focus(Some(SessionId(1)), WindowFocus::Focused, &mut Vec::new());
    assert_eq!(told(&mut panes, 600), [narrow, narrow]);
}

/// After a restart of the daemon, which knows of no claim, the window with the keyboard claims
/// again; so it does a session that another one shows at its own size.
#[test]
fn the_window_with_the_keyboard_claims_what_it_attaches() {
    for (window, count) in [(WindowFocus::Focused, 2), (WindowFocus::Unfocused, 1)] {
        let (mut panes, own) = shown(window);
        panes.reconnect();
        assert_eq!(told(&mut panes, AREA.width), vec![own; count], "{window:?}");
    }
}

/// A claim that waits for the first screen is one of the size the pane has then.
#[test]
fn a_pane_that_changed_before_its_first_screen_claims_its_size() {
    let mut panes = panes();
    let session = SessionId(1);
    panes.show(None, Some(session));
    let first = told(&mut panes, AREA.width);
    for _ in 0..2 {
        // Again with each layout: the claim stays.
        panes.sync_focus(Some(session), WindowFocus::Focused, &mut Vec::new());
    }
    assert_eq!(told(&mut panes, 600), [], "it would be no claim, but a size that changed");
    panes.apply(&snapshot(1, first[0]), &mut Vec::new()).unwrap();
    let sizes = told(&mut panes, 600);
    assert_eq!(sizes.len(), 2, "{sizes:?}");
    assert!(sizes[0] == sizes[1] && sizes[0] != first[0]);
}

/// A claim that could not be told yet goes with the keyboard, which another window may have when it
/// could be: that of a pane that a zoom hid, and that of one without its first screen.
#[test]
fn a_claim_ends_with_the_keyboard() {
    let session = Some(SessionId(1));
    let visit = |panes: &mut Panes, width| {
        for window in [WindowFocus::Focused, WindowFocus::Unfocused] {
            panes.sync_focus(session, window, &mut Vec::new());
            told(panes, width);
        }
    };
    let (mut zoomed, mut waiting) = (panes(), panes());
    zoomed.show(Some(&three()), session);
    let own = told(&mut zoomed, AREA.width);
    zoomed.toggle_zoom(SessionId(1));
    visit(&mut zoomed, AREA.width);
    zoomed.end_zoom();
    assert_eq!(told(&mut zoomed, AREA.width), own[1..], "attached, not claimed");

    waiting.show(None, session);
    let first = told(&mut waiting, AREA.width);
    visit(&mut waiting, 600);
    waiting.apply(&snapshot(1, first[0]), &mut Vec::new()).unwrap();
    assert_eq!(told(&mut waiting, 600).len(), 1, "its size, no claim");
}

#[test]
fn a_session_left_and_shown_again_before_the_next_layout_ends_attached() {
    let mut panes = panes();
    let mut out = Vec::new();
    panes.show(None, Some(SessionId(1)));
    panes.lay_out(AREA, SIZES, cell(), &mut out);
    out.clear();
    panes.show(None, Some(SessionId(2)));
    panes.show(None, Some(SessionId(1)));
    panes.lay_out(AREA, SIZES, cell(), &mut out);
    let viewport = panes.view(SessionId(1)).unwrap().grid_size().unwrap();
    let session = SessionId(1);
    let expected = [Action::DetachSession(session), Action::AttachSession { session, viewport }];
    assert_eq!(out, expected, "attached last, or the daemon sends the pane nothing more");
}

#[test]
fn without_a_layout_the_focused_session_fills_the_area_and_zoom_ends_with_a_change() {
    let mut panes = panes();
    let mut out = Vec::new();
    panes.show(None, Some(SessionId(4)));
    panes.lay_out(AREA, SIZES, cell(), &mut out);
    assert_eq!(panes.geometry.frames.len(), 1);
    assert_eq!(panes.geometry.frames[0].rect, AREA);
    panes.show(Some(&three()), Some(SessionId(1)));
    panes.toggle_zoom(SessionId(2));
    assert_eq!(panes.zoomed(), Some(SessionId(2)));
    let mut ratio = three();
    assert!(ratio.set_ratio(0, 300));
    panes.show(Some(&ratio), Some(SessionId(1)));
    assert_eq!(panes.zoomed(), Some(SessionId(2)), "a ratio change keeps the zoom");
    panes.show(Some(&three().without(SessionKey(3)).unwrap()), Some(SessionId(1)));
    assert_eq!(panes.zoomed(), None, "a pane went: the zoom ends");
    panes.toggle_zoom(SessionId(9));
    assert_eq!(panes.zoomed(), None, "no pane shows 9");
}

#[test]
fn only_the_focused_pane_of_a_focused_window_has_the_focus() {
    let mut panes = panes();
    let mut out = Vec::new();
    panes.show(Some(&three()), Some(SessionId(1)));
    panes.lay_out(AREA, SIZES, cell(), &mut out);
    panes.sync_focus(Some(SessionId(2)), WindowFocus::Focused, &mut out);
    let focus =
        |panes: &Panes, id| panes.list.iter().find(|p| p.session == SessionId(id)).unwrap().focus;
    assert_eq!(focus(&panes, 2), WindowFocus::Focused);
    assert_eq!(focus(&panes, 1), WindowFocus::Unfocused);
    panes.sync_focus(Some(SessionId(2)), WindowFocus::Unfocused, &mut out);
    assert_eq!(focus(&panes, 2), WindowFocus::Unfocused);
}
