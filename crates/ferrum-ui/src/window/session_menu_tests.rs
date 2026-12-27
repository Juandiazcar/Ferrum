//! A session's menu (`docs/09` §2, Q-60): by the right button, the `…` and the keyboard, on the
//! session of its row and not on the focused one; *Hide pane*.

use ferrum_project::{Axis, Layout, SessionKey, Side};
use ferrum_proto::SessionId;

use super::focus::FocusStop;
use super::pane_tests::{Pane, saved, side_by_side};
use super::sidebar_tests::{SIZE, named, press, row_center, typed};
use super::*;
use crate::Command;
use crate::input::{Modifiers, NamedKey};
use crate::overlay::Overlay;
use crate::widgets::PointerButton;
use crate::widgets::sidebar::{RenameTarget, SidebarRow};

/// The row of session 2; session 1 has the keyboard.
const SECOND: SidebarRow = SidebarRow::Session(0, 1);
const ZOOM: usize = 1;
const SPLIT_DOWN: usize = 3;
const FIND: usize = 4;
const RENAME: usize = 5;
const HIDE: usize = 6;
const CLOSE: usize = 7;

fn pane() -> Pane {
    Pane::new(SIZE, Some(side_by_side()))
}

/// Chooses item number `item` of the open menu by keyboard.
pub(super) fn choose(pane: &mut Pane, item: usize) -> Vec<Action> {
    assert!(matches!(pane.view.layers.overlay, Some(Overlay::Menu(_))), "a menu is open");
    for _ in 0..item {
        let _down = named(&mut pane.view, NamedKey::Down, Modifiers::NONE);
    }
    named(&mut pane.view, NamedKey::Enter, Modifiers::NONE)
}

fn right_click(pane: &mut Pane, row: SidebarRow) {
    let at = row_center(&pane.view, row);
    let _opened = press(&mut pane.view, PointerButton::Right, at);
}

#[test]
fn the_menu_of_a_row_acts_on_its_session_and_not_on_the_focused_one() {
    let mut pane = pane();
    right_click(&mut pane, SECOND);
    let _renaming = choose(&mut pane, RENAME);
    let renaming = pane.view.sidebar.renaming().map(|(target, _)| target);
    assert_eq!(renaming, Some(RenameTarget::Session(SessionId(2))));

    let mut pane = self::pane();
    right_click(&mut pane, SECOND);
    let out = choose(&mut pane, CLOSE);
    assert!(out.contains(&Action::CloseSession(SessionId(2))), "{out:?}");

    let mut pane = self::pane();
    right_click(&mut pane, SECOND);
    let out = choose(&mut pane, HIDE);
    assert_eq!(saved(&out), Some(&Layout::Pane { session: SessionKey(1) }));
    assert_eq!(pane.view.model.focused, Some(SessionId(1)), "the focus stays");

    let mut pane = self::pane();
    right_click(&mut pane, SECOND);
    let out = choose(&mut pane, SPLIT_DOWN);
    let split = Action::SplitPane { session: SessionId(2), axis: Axis::Vertical };
    assert!(out.contains(&split), "{out:?}");

    let mut pane = self::pane();
    pane.view.set_protocol_minor(ferrum_proto::SEARCH_MINOR);
    let _zoomed = pane.command(Command::ZoomPane);
    right_click(&mut pane, SECOND);
    let out = choose(&mut pane, FIND);
    assert!(out.contains(&Action::FocusSession(SessionId(2))), "{out:?}");
    assert_eq!(pane.view.search.bar.as_ref().map(|bar| bar.session), Some(SessionId(2)));
    assert_eq!(pane.view.panes.zoomed(), None, "pane 2 is on screen");
}

#[test]
fn the_more_button_and_the_menu_key_open_it_and_the_rail_has_no_button() {
    let mut pane = pane();
    let rect = |pane: &Pane| {
        let view = &pane.view;
        view.sidebar.rect_of(&view.model, view.sidebar_place(), SECOND).unwrap()
    };
    let end = |rect: Rect| Point::new(rect.right() - 4, rect.y + rect.height / 2);
    let at = end(rect(&pane));
    let _opened = press(&mut pane.view, PointerButton::Left, at);
    let out = choose(&mut pane, CLOSE);
    assert!(out.contains(&Action::CloseSession(SessionId(2))), "{out:?}");

    pane.view.set_focus(Some(FocusStop::Row(SECOND)));
    let _opened = named(&mut pane.view, NamedKey::F(10), Modifiers::SHIFT);
    let out = choose(&mut pane, CLOSE);
    assert!(out.contains(&Action::CloseSession(SessionId(2))), "{out:?}");

    pane.view.command(Command::ToggleSidebar, &mut Vec::new());
    let at = end(rect(&pane));
    let out = press(&mut pane.view, PointerButton::Left, at);
    assert!(pane.view.layers.overlay.is_none());
    assert!(out.contains(&Action::FocusSession(SessionId(2))), "a click on the dot: {out:?}");
}

#[test]
fn zoom_of_the_menu_takes_the_focus_and_toggles() {
    let mut pane = pane();
    let _zoomed = pane.command(Command::ZoomPane);
    right_click(&mut pane, SECOND);
    let out = choose(&mut pane, ZOOM);
    assert!(out.contains(&Action::FocusSession(SessionId(2))), "{out:?}");
    assert_eq!(pane.view.panes.zoomed(), Some(SessionId(2)), "from the zoom of pane 1");
    right_click(&mut pane, SECOND);
    let _back = choose(&mut pane, ZOOM);
    assert_eq!(pane.view.panes.zoomed(), None);
}

#[test]
fn the_zoomed_pane_hides_and_the_others_show() {
    let mut three = side_by_side();
    assert!(three.split(SessionKey(2), SessionKey(3), Axis::Vertical, Side::After));
    let mut pane = Pane::new(SIZE, Some(three.clone()));
    let _zoomed = pane.command(Command::ZoomPane);
    let out = pane.command(Command::HidePane);
    let rest = three.without(SessionKey(1)).unwrap();
    assert_eq!(saved(&out), Some(&rest));
    let focus = out.iter().position(|a| *a == Action::FocusSession(SessionId(2))).unwrap();
    let save = out.iter().position(|a| matches!(a, Action::SaveLayout(_))).unwrap();
    assert!(focus < save, "else the app would show the hidden session again");
    pane.echo(&out);
    let out = pane.event(&UiEvent::Modifiers(Modifiers::NONE));
    assert_eq!(pane.view.panes.zoomed(), None);
    assert_eq!(pane.view.panes.geometry.frames.len(), 2);
    assert!(out.contains(&Action::DetachSession(SessionId(1))), "{out:?}");
}

#[test]
fn the_last_pane_stays_and_a_hidden_session_shows_beside_it() {
    let mut pane = Pane::new(SIZE, None);
    assert_eq!(saved(&pane.command(Command::HidePane)), None);
    right_click(&mut pane, SidebarRow::Session(0, 0));
    // *Zoom pane* and *Hide pane* are disabled, so *Close session* is the fifth stop.
    let out = choose(&mut pane, 5);
    assert!(out.contains(&Action::CloseSession(SessionId(1))), "{out:?}");
    right_click(&mut pane, SECOND);
    let out = choose(&mut pane, 2); // after *Rename*: the others need a pane
    assert!(out.contains(&Action::OpenInSplit(SessionId(2))), "{out:?}");
}

#[test]
fn a_session_of_a_project_not_shown_can_be_renamed_and_closed() {
    let mut pane = pane();
    let mut model = pane.view.model().clone();
    let mut other = model.projects[0].clone();
    other.id = ferrum_proto::ProjectId(ferrum_proto::Uuid::from_u128(2));
    other.sessions.truncate(1);
    other.sessions[0].id = SessionId(9);
    model.projects.push(other);
    pane.view.set_model(model);
    right_click(&mut pane, SidebarRow::Session(1, 0));
    let out = choose(&mut pane, 2);
    assert!(out.contains(&Action::CloseSession(SessionId(9))), "{out:?}");
}

#[test]
fn the_menu_goes_with_its_session() {
    let mut pane = pane();
    right_click(&mut pane, SECOND);
    let mut model = pane.view.model().clone();
    model.projects[0].sessions.remove(1);
    pane.view.set_model(model);
    assert!(pane.view.layers.overlay.is_none());
}

/// Another daemon numbers its sessions from 1 again: *Close session* would end another program.
#[test]
fn the_menu_of_a_session_goes_with_the_connection() {
    let mut pane = pane();
    right_click(&mut pane, SECOND);
    pane.view.disconnected();
    assert!(pane.view.layers.overlay.is_none());

    right_click(&mut pane, SECOND); // on the frozen panes
    let _asked = pane.view.apply(&ferrum_proto::DaemonMessage::Synced, &mut Vec::new());
    assert!(pane.view.layers.overlay.is_none());

    right_click(&mut pane, SidebarRow::Project(0));
    pane.view.disconnected();
    assert!(pane.view.layers.overlay.is_some(), "a project keeps its id");
}

/// Another window can change the layout, which ends a zoom, while the menu is open.
#[test]
fn show_all_panes_never_zooms_and_zoom_pane_never_ends_a_zoom() {
    let mut pane = pane();
    let _zoomed = pane.command(Command::ZoomPane);
    let _opened = pane.command(Command::SessionMenu);
    let mut three = side_by_side();
    assert!(three.split(SessionKey(2), SessionKey(3), Axis::Vertical, Side::After));
    pane.view.set_model(Model { layout: Some(three), ..pane.view.model().clone() });
    assert_eq!(pane.view.panes.zoomed(), None);
    let _shown = choose(&mut pane, ZOOM);
    assert_eq!(pane.view.panes.zoomed(), None);

    let _opened = pane.command(Command::SessionMenu);
    pane.view.panes.toggle_zoom(SessionId(1));
    let _still = choose(&mut pane, ZOOM);
    assert_eq!(pane.view.panes.zoomed(), Some(SessionId(1)));
}

/// Its `…` stays on screen, so the way back must work there too; it is still the last pane.
#[test]
fn a_zoomed_pane_that_is_alone_shows_all_panes_and_does_not_hide() {
    let mut pane = Pane::new(SIZE, None);
    let _zoomed = pane.command(Command::ZoomPane);
    let _opened = pane.command(Command::SessionMenu);
    let out = choose(&mut pane, HIDE); // Close session, for Hide pane is disabled
    assert!(out.contains(&Action::CloseSession(SessionId(1))), "{out:?}");
    let _opened = pane.command(Command::SessionMenu);
    let _shown = choose(&mut pane, ZOOM);
    assert_eq!(pane.view.panes.zoomed(), None);
}

/// The rail shows no names: a rename there would take the keyboard and show nothing.
#[test]
fn a_rename_expands_the_rail() {
    let renames: [fn(&mut Pane); 3] = [
        |pane| {
            let _opened = pane.command(Command::SessionMenu);
            let _chosen = choose(pane, RENAME);
        },
        |pane| {
            let _renaming = pane.command(Command::RenameSession);
        },
        |pane| {
            pane.view.set_focus(Some(FocusStop::Row(SidebarRow::Project(0))));
            let _renaming = pane.command(Command::RenameSession);
        },
    ];
    for rename in renames {
        let mut pane = pane();
        let wide = pane.view.spec.sidebar;
        let _rail = pane.command(Command::ToggleSidebar);
        assert_ne!(pane.view.spec.sidebar, wide);
        rename(&mut pane);
        assert!(pane.view.sidebar.renaming().is_some());
        assert_eq!(pane.view.spec.sidebar, wide);
    }
}

/// The new name would go to another session.
#[test]
fn a_rename_of_a_session_goes_with_the_connection() {
    let mut pane = pane();
    pane.view.open_palette();
    typed(&mut pane.view, "rename session");
    let _naming = named(&mut pane.view, NamedKey::Enter, Modifiers::NONE);
    assert!(pane.view.layers.overlay.is_some(), "it asks for the name");
    pane.view.disconnected();
    assert!(pane.view.layers.overlay.is_none());

    pane.view.open_palette();
    pane.view.disconnected();
    typed(&mut pane.view, "rename session");
    let _nothing = named(&mut pane.view, NamedKey::Enter, Modifiers::NONE);
    typed(&mut pane.view, "x");
    let out = named(&mut pane.view, NamedKey::Enter, Modifiers::NONE);
    assert!(!out.iter().any(|action| matches!(action, Action::RenameSession { .. })), "{out:?}");
    pane.view.close_overlay();

    right_click(&mut pane, SECOND);
    let _renaming = choose(&mut pane, RENAME);
    assert!(pane.view.sidebar.renaming().is_some());
    pane.view.disconnected();
    assert!(pane.view.sidebar.renaming().is_none());
}
