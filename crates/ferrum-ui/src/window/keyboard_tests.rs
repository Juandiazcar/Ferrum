//! The sidebar and its overlays from the keyboard (`docs/09` §10: "Everything reachable by
//! keyboard"; FR-UI-014): F2 on the focused row, the project menu by the Menu key and its
//! command, the keyboard's reorder and move, the empty state's buttons as focus stops; and an
//! overlay that shrinks repaints what it uncovered.

use ferrum_proto::{ProjectId, Uuid};
use ferrum_render::font::{Family, Fonts};
use ferrum_render::{Glyphs, Target};

use super::focus::FocusStop;
use super::sidebar_tests::{SIZE, model, named, window};
use super::*;
use crate::input::{Modifiers, NamedKey};
use crate::overlay::Overlay;
use crate::widgets::empty::EmptyButton;
use crate::widgets::sidebar::{RenameTarget, SidebarRow};
use crate::widgets::{Click, PointerButton};

#[test]
fn f2_renames_the_row_with_the_keyboard() {
    let mut view = window(model());
    view.set_focus(Some(FocusStop::Row(SidebarRow::Project(0))));
    let _out = named(&mut view, NamedKey::F(2), Modifiers::NONE);
    let project = view.model.projects[0].id;
    assert!(
        matches!(view.sidebar.renaming(), Some((RenameTarget::Project(id), _)) if id == project)
    );
    let mut view = window(model());
    view.set_focus(Some(FocusStop::Row(SidebarRow::Session(0, 1))));
    let _out = named(&mut view, NamedKey::F(2), Modifiers::NONE);
    assert!(matches!(view.sidebar.renaming(), Some((RenameTarget::Session(SessionId(2)), _))));
}

#[test]
fn the_project_menu_opens_from_the_keyboard() {
    let mut view = window(model());
    view.set_focus(Some(FocusStop::Row(SidebarRow::Session(0, 0))));
    let _out = named(&mut view, NamedKey::Menu, Modifiers::NONE);
    assert!(matches!(view.layers.overlay, Some(Overlay::Menu(_))), "the Menu key");
    let _out = named(&mut view, NamedKey::Escape, Modifiers::NONE);
    assert!(view.layers.overlay.is_none());
    let _out = named(&mut view, NamedKey::F(10), Modifiers::SHIFT);
    assert!(matches!(view.layers.overlay, Some(Overlay::Menu(_))), "project_menu: Shift+F10");
}

#[test]
fn projects_and_sessions_move_from_the_keyboard() {
    let mut second = model();
    let mut other = second.projects[0].clone();
    other.id = ProjectId(Uuid::from_u128(2));
    other.sessions.clear();
    second.projects.push(other);
    let mut view = window(second);
    view.set_focus(Some(FocusStop::Row(SidebarRow::Session(0, 0))));
    let alt_shift = Modifiers::ALT.with(Modifiers::SHIFT);
    let out = named(&mut view, NamedKey::Down, alt_shift);
    let project = view.model.projects[0].id;
    assert!(out.contains(&Action::MoveSession { session: SessionId(1), project, index: 1 }));
    assert_eq!(view.chrome_focus(), Some(FocusStop::Row(SidebarRow::Session(0, 1))), "it follows");
    let out = named(&mut view, NamedKey::Right, alt_shift);
    let target = view.model.projects[1].id;
    assert!(out.contains(&Action::MoveSession {
        session: SessionId(2),
        project: target,
        index: 0
    }));
    view.set_focus(Some(FocusStop::Row(SidebarRow::Project(1))));
    let out = named(&mut view, NamedKey::Up, alt_shift);
    assert!(out.contains(&Action::ReorderProject { project: target, index: 0 }));
    let out = named(&mut view, NamedKey::Up, alt_shift);
    assert!(!out.iter().any(|a| matches!(a, Action::ReorderProject { .. })), "already first");
}

#[test]
fn the_empty_states_buttons_are_focus_stops() {
    let mut view = window(Model { is_connected: true, ..Model::default() });
    let ctrl_shift = Modifiers::CTRL.with(Modifiers::SHIFT);
    let _out = named(&mut view, NamedKey::F(6), ctrl_shift);
    let mut stops = Vec::new();
    for _ in 0..16 {
        stops.extend(view.chrome_focus());
        let _out = named(&mut view, NamedKey::Tab, Modifiers::NONE);
    }
    let quick = FocusStop::Empty(EmptyButton::QuickTerminal);
    assert!(
        stops.contains(&FocusStop::Empty(EmptyButton::ChooseFolders)) && stops.contains(&quick)
    );
    view.set_focus(Some(quick));
    let out = named(&mut view, NamedKey::Enter, Modifiers::NONE);
    assert!(out.contains(&Action::QuickTerminal));
}

/// Paints `view` into `pixels` (a buffer `age` frames old) with `glyphs`.
fn painted(view: &mut WindowView, glyphs: &mut Glyphs, pixels: &mut [u32], age: u8) {
    let mut target = Target::new(pixels, SIZE.0, SIZE.1).unwrap();
    let _damage = view.paint(glyphs, &mut target, age);
}

/// The menu shrinks to its confirmation: the frame equals one painted from scratch.
#[test]
#[cfg_attr(
    miri,
    ignore = "tiny-skia 0.12 picks its tail stages by comparing function pointers (RasterPipelineBuilder::compile), which Miri gives distinct addresses, so its 16-pixel stages panic past the tile (pipeline/mod.rs:205): a Miri limitation, not UB here; native runs on the three OS cover it"
)]
fn a_shrinking_overlay_repaints_what_it_uncovered() {
    let mut glyphs = Glyphs::new(Fonts::new(Family::Embedded, None).unwrap(), 3 << 20);
    let open_and_confirm = |view: &mut WindowView, glyphs: &mut Glyphs, pixels: &mut [u32]| {
        view.set_focus(Some(FocusStop::Row(SidebarRow::Project(0))));
        let _out = named(view, NamedKey::Menu, Modifiers::NONE);
        painted(view, glyphs, pixels, 0);
        let _out = named(view, NamedKey::Tab, Modifiers::SHIFT);
        let _out = named(view, NamedKey::Enter, Modifiers::NONE); // Remove: the confirmation
    };
    let size = usize::try_from(SIZE.0 * SIZE.1).unwrap();
    let mut reused = vec![0; size];
    let mut view = window(model());
    open_and_confirm(&mut view, &mut glyphs, &mut reused);
    painted(&mut view, &mut glyphs, &mut reused, 1);
    let mut fresh = vec![0; size];
    let mut reference = window(model());
    open_and_confirm(&mut reference, &mut glyphs, &mut vec![0; size]);
    painted(&mut reference, &mut glyphs, &mut fresh, 0);
    assert!(reused == fresh, "no pixel of the larger menu is left behind");
}

#[test]
fn the_empty_states_buttons_show_hover_and_pressed() {
    let mut view = window(Model { is_connected: true, ..Model::default() });
    let (_, buttons) = view.empty_card().unwrap();
    let (button, rect) = buttons[1];
    let point = Point::new(rect.x + rect.width / 2, rect.y + rect.height / 2);
    let mut out = Vec::new();
    view.handle(&UiEvent::PointerMoved(point), &mut out);
    assert_eq!(view.layers.empty.hovered, Some(button));
    let click = Click { button: PointerButton::Left, point, at: std::time::Instant::now() };
    view.handle(&UiEvent::Button(click, ButtonState::Pressed), &mut out);
    assert_eq!(view.layers.empty.pressed, Some(button), "held down");
    view.handle(&UiEvent::Button(click, ButtonState::Released), &mut out);
    assert_eq!(view.layers.empty.pressed, None, "let go");
}
