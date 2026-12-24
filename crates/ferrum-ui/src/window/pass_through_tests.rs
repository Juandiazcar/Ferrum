//! The sign of the pass-through mode, and the ways out of it.

use std::time::Instant;

use ferrum_config::{ActionName, Binding, Chord, Keybindings, Settings};

use super::super::pane_tests::{Pane, press};
use super::super::{ButtonState, Notice, SettingsChange, UiEvent};
use super::*;
use crate::action::Command;
use crate::input::{Key, KeyEvent, Modifiers, NamedKey};
use crate::model::Model;
use crate::widgets::{Click, PointerButton};

const SIZE: (u32, u32) = (1_000, 700);

/// A window in the mode, entered as from the command palette.
fn pane() -> Pane {
    let mut pane = Pane::new(SIZE, None);
    pane.view.command(Command::PassThrough, &mut Vec::new());
    pane
}

fn is_on(pane: &Pane) -> bool {
    pane.view.pass_through == PassThrough::On
}

fn middle(pane: &Pane) -> Point {
    let item = pane.view.status_parts().0;
    Point::new(item.x + item.width / 2, item.y + item.height / 2)
}

/// How many pixels of the item have the accent.
#[cfg(not(miri))]
fn accents(pane: &mut Pane) -> usize {
    let mut pixels = vec![0; (SIZE.0 * SIZE.1) as usize];
    let mut target = ferrum_render::Target::new(&mut pixels, SIZE.0, SIZE.1).unwrap();
    pane.view.paint(&mut pane.glyphs, &mut target, 0);
    let item = pane.view.status_parts().0;
    let accent = pane.view.theme.chrome.accent.pixel();
    let row = |y: u32| ((y * SIZE.0 + item.x) as usize)..((y * SIZE.0 + item.right()) as usize);
    (item.y..item.bottom()).flat_map(row).filter(|at| pixels[*at] == accent).count()
}

#[test]
#[cfg(not(miri))] // tiny-skia, as the other paint tests
fn the_status_bar_says_so_whatever_else_it_shows() {
    let mut pane = pane();
    let area = |pane: &Pane| {
        let item = pane.view.status_parts().0;
        (item.width * item.height) as usize
    };
    let half = area(&pane) / 2;
    assert!(half > 0 && accents(&mut pane) > half);
    pane.view.notify(&Notice::OpenFailed);
    assert!(accents(&mut pane) > half, "with a notice");
    for model in [
        Model { is_connected: false, ..pane.view.model().clone() },
        Model { refused: Some("9.0".into()), ..pane.view.model().clone() },
    ] {
        pane.view.set_model(model);
        assert!(accents(&mut pane) > half, "with the daemon away or refusing");
    }
    pane.view.command(Command::PassThrough, &mut Vec::new());
    assert_eq!(area(&pane), 0);
}

#[test]
fn a_click_on_it_ends_the_mode_and_reaches_no_program() {
    let mut pane = pane();
    let refused = Model { refused: Some("9.0".into()), ..pane.view.model().clone() };
    pane.view.set_model(refused);
    let at = middle(&pane);
    let over = pane.event(&UiEvent::PointerMoved(at));
    assert_eq!(over, [Action::SetCursor(CursorIcon::Pointer), Action::Redraw]);
    let click = |button| Click { button, point: at, at: Instant::now() };
    let _right = pane.event(&UiEvent::Button(click(PointerButton::Right), ButtonState::Pressed));
    assert!(is_on(&pane), "the left button only");
    let mut out = pane.button(at, ButtonState::Pressed, Instant::now());
    out.extend(pane.button(at, ButtonState::Released, Instant::now()));
    assert!(!is_on(&pane));
    assert_eq!(out, [Action::SetCursor(CursorIcon::Default), Action::Redraw], "and no restart");
    let out = pane.button(at, ButtonState::Pressed, Instant::now());
    assert!(out.contains(&Action::Command(Command::RestartDaemon)), "the bar's own offer again");
}

#[test]
fn leaving_it_gives_the_pointer_back() {
    let mut pane = pane();
    let _over = pane.event(&UiEvent::PointerMoved(middle(&pane)));
    let left = pane.event(&UiEvent::PointerLeft);
    assert_eq!(left, [Action::SetCursor(CursorIcon::Default), Action::Redraw]);
}

/// The ways out by keyboard: the shortcut, also one chosen while the mode is on.
#[test]
fn a_new_shortcut_ends_the_mode_too() {
    let mut pane = pane();
    let mut bindings = Keybindings::default();
    let action = ActionName::try_from("pass_through".to_owned()).unwrap();
    bindings.bindings.push(Binding::new(action, Chord::parse("Ctrl+Shift+F12")));
    let settings = Settings::default();
    let change = SettingsChange { before: &settings, after: &settings, bindings: &bindings };
    pane.view.apply_settings(change, crate::Theme::ferrum_dark().unwrap());
    let _old = pane.event(&UiEvent::Key(press(Command::PassThrough)));
    assert!(is_on(&pane), "the old one is the program's now");
    let modifiers = Modifiers::CTRL.with(Modifiers::SHIFT);
    let key = KeyEvent::press(Key::Named(NamedKey::F(12)), modifiers);
    let _new = pane.event(&UiEvent::Key(key));
    assert!(!is_on(&pane));
}
