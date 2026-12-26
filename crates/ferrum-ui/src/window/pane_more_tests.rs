//! The `…` of a pane (`docs/09` §4, Q-60): when it shows, where, what a click on it does, and that
//! the program and its grid notice nothing of it.

use std::time::Instant;

use ferrum_proto::{Modes, SessionId};

use super::pane_tests::{Pane, side_by_side};
use super::session_menu_tests::choose;
use super::sidebar_tests::SIZE;
use super::*;
use crate::Command;
use crate::widgets::{Click, PointerButton};

fn pane() -> Pane {
    Pane::new(SIZE, Some(side_by_side()))
}

fn center(rect: Rect) -> Point {
    Point::new(rect.x + rect.width / 2, rect.y + rect.height / 2)
}

fn shown(pane: &Pane) -> Option<SessionId> {
    pane.view.more_button().map(|(session, _)| session)
}

/// Puts the pointer on the `…` of the pane of `session`.
fn point_at(pane: &mut Pane, session: u64) -> (Rect, Vec<Action>) {
    let _over = pane.event(&UiEvent::PointerMoved(center(pane.frame(session).rect)));
    let (_, rect) = pane.view.more_button().unwrap();
    let out = pane.event(&UiEvent::PointerMoved(center(rect)));
    (rect, out)
}

#[test]
fn it_shows_in_the_pane_under_the_pointer_and_a_move_in_it_paints_nothing() {
    let mut pane = pane();
    assert_eq!(shown(&pane), None);
    let at = center(pane.frame(2).rect);
    let out = pane.event(&UiEvent::PointerMoved(at));
    assert_eq!(shown(&pane), Some(SessionId(2)));
    assert!(out.contains(&Action::Redraw));
    assert!(!out.iter().any(|a| matches!(a, Action::ResizeSession { .. })), "the grid stays");
    let out = pane.event(&UiEvent::PointerMoved(Point::new(at.x + 9, at.y + 9)));
    assert!(!out.contains(&Action::Redraw), "{out:?}");
    let _left = pane.event(&UiEvent::PointerLeft);
    assert_eq!(shown(&pane), None);
}

#[test]
fn a_click_opens_the_menu_of_its_pane_and_reaches_no_program() {
    let mut pane = pane();
    let size = pane.view.pane_view(SessionId(2)).unwrap().grid_size().unwrap();
    let modes = Modes(Modes::MOUSE_ANY.0 | Modes::MOUSE_SGR.0);
    let _shown = pane.view.apply(&tests::snapshot(SessionId(2), size, modes), &mut Vec::new());
    let over = pane.event(&UiEvent::PointerMoved(center(pane.frame(2).rect)));
    assert!(over.iter().any(|a| matches!(a, Action::Input { .. })), "it tracks the pointer");

    let (rect, mut out) = point_at(&mut pane, 2);
    for button in [PointerButton::Right, PointerButton::Middle, PointerButton::Left] {
        let click = Click { button, point: center(rect), at: Instant::now() };
        out.extend(pane.event(&UiEvent::Button(click, ButtonState::Pressed)));
        out.extend(pane.event(&UiEvent::Button(click, ButtonState::Released)));
    }
    let told = |a: &Action| {
        matches!(a, Action::Input { .. } | Action::Select { .. } | Action::FocusSession(_))
    };
    assert!(!out.iter().any(told), "{out:?}");
    let out = choose(&mut pane, 7);
    assert!(out.contains(&Action::CloseSession(SessionId(2))), "not the focused one: {out:?}");
}

#[test]
fn a_zoomed_pane_shows_the_way_back_without_the_pointer() {
    let mut pane = pane();
    let _zoomed = pane.command(Command::ZoomPane);
    assert_eq!(shown(&pane), Some(SessionId(1)));
    let _left = pane.event(&UiEvent::PointerLeft);
    let (_, rect) = pane.view.more_button().unwrap();
    let _pressed = pane.button(center(rect), ButtonState::Pressed, Instant::now());
    let _released = pane.button(center(rect), ButtonState::Released, Instant::now());
    let _back = choose(&mut pane, 1); // *Show all panes*
    assert_eq!(pane.view.panes.zoomed(), None);
}

#[test]
fn it_lies_over_no_search_bar_no_scrollbar_and_no_card() {
    let mut pane = pane();
    pane.view.set_protocol_minor(ferrum_proto::SEARCH_MINOR);
    let (free, _) = point_at(&mut pane, 1);
    let frame = pane.frame(1).rect;
    let bar = pane.view.settings.chrome.scrollbar_width.get();
    assert!(free.right() + u32::from(bar) <= frame.right());
    let _found = pane.command(Command::Find);
    let search = pane.view.search_area().unwrap();
    let (_, below) = pane.view.more_button().unwrap();
    assert!(below.intersect(&search).is_empty() && below.y > free.y, "{below:?} {search:?}");

    // A pane too low for the card of its ended session and the button has the card.
    let mut pane = Pane::new((700, 170), Some(side_by_side()));
    let mut model = pane.view.model().clone();
    model.projects[0].sessions[0].state = crate::model::SessionState::Exited;
    pane.view.set_model(model);
    let _over = pane.event(&UiEvent::PointerMoved(center(pane.frame(1).rect)));
    let cards: Vec<Rect> =
        pane.view.ended.shown().map(crate::widgets::ended::EndedCard::rect).collect();
    assert_eq!(cards.len(), 1);
    let more = pane.view.more_button().map(|(_, rect)| rect).unwrap_or_default();
    assert!(cards.iter().all(|card| card.intersect(&more).is_empty()), "{cards:?} {more:?}");
}

#[test]
fn its_tooltip_has_the_name_and_the_shortcut_that_opens_it_too() {
    let mut pane = pane();
    let (_, out) = point_at(&mut pane, 2);
    assert!(out.iter().any(|a| matches!(a, Action::StartTimer(_))), "{out:?}");
    assert!(pane.view.timer(0));
    let (tooltip, _) = pane.view.layers.tooltip.as_ref().unwrap();
    assert_eq!(tooltip.lines(), ["Open the session menu", "Ctrl+Shift+F10"]);
    let _away = pane.event(&UiEvent::PointerMoved(center(pane.frame(2).rect)));
    assert!(pane.view.layers.tooltip.is_none());

    let _opened = pane.command(Command::SessionMenu);
    let out = choose(&mut pane, 7);
    assert!(out.contains(&Action::CloseSession(SessionId(1))), "the focused one: {out:?}");
}
