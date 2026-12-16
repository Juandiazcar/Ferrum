//! The refused-split shake through the app (`docs/09` §4, §10): the window's actions, run
//! through the app's dispatch (`App::dispatch`, what `run_actions` calls), arm one wake-up a step
//! (`pending.animation_at`, which the event loop waits for); each wake-up, fired as the event loop
//! fires it (`step_animation`, what `new_events` calls), steps the window, and after the last
//! nothing is armed (`NFR-PERF-06`). A disconnect does not stop the shake halfway.

use std::time::{Duration, Instant};

use ferrum_ui::input::{Key, KeyEvent, Modifiers};

use super::*;
use crate::app::commands::step_animation;

/// A window too small for a split, focused on session 1.
fn small_window() -> WindowView {
    let keymap = Keymap::new(Platform::Other, &Keybindings::default());
    let style = WindowStyle { platform: Platform::Other, titlebar: TitlebarStyle::Custom };
    let mut view =
        WindowView::new(style, &Settings::default(), Theme::ferrum_dark().unwrap(), keymap);
    let glyphs = ferrum_render::Glyphs::new(
        ferrum_render::font::Fonts::new(ferrum_render::font::Family::Embedded, None).unwrap(),
        1 << 20,
    );
    let mut out = Vec::new();
    view.handle(&UiEvent::Resized { size: (400, 300), scale_factor: 1.0 }, &mut out);
    view.set_model(Model { focused: Some(SessionId(1)), ..Model::default() });
    view.prepare(&glyphs, &mut out).unwrap();
    view
}

/// Runs `actions` through the app's dispatch.
fn dispatch(h: &mut Harness, actions: &mut Vec<Action>) {
    for action in actions.drain(..) {
        assert_eq!(h.app.dispatch(action), None);
    }
}

/// Fires the armed wake-ups until none is left; how many fired.
fn run_to_the_end(h: &mut Harness, view: &mut WindowView) -> usize {
    let mut wakes = 0;
    while let Some(at) = h.app.pending.animation_at {
        assert!(at <= Instant::now() + Duration::from_millis(120), "armed within the step");
        let mut actions = Vec::new();
        assert!(step_animation(&mut h.app.pending, Some(view), at, &mut actions));
        wakes += 1;
        dispatch(h, &mut actions);
        assert!(wakes <= 3, "the shake ends");
    }
    wakes
}

fn refuse_split(h: &mut Harness, view: &mut WindowView) {
    let split = KeyEvent::press(Key::Char('d'), Modifiers::CTRL.with(Modifiers::SHIFT));
    let mut actions = Vec::new();
    view.handle(&UiEvent::Key(split), &mut actions); // refused: the pane is too small
    dispatch(h, &mut actions);
    assert!(h.app.pending.animation_at.is_some(), "the dispatch armed the first step");
}

#[test]
fn the_shake_wakes_the_app_once_a_step_and_then_never() {
    for minor in [0, PROJECTS_MINOR] {
        let mut h = harness(minor);
        let mut view = small_window();
        refuse_split(&mut h, &mut view);
        assert_eq!(run_to_the_end(&mut h, &mut view), 3, "1.{minor}: one a step, none after");
        let mut actions = Vec::new();
        let later = Instant::now() + Duration::from_secs(1);
        assert!(!step_animation(&mut h.app.pending, Some(&mut view), later, &mut actions));
    }
}

#[test]
fn a_disconnect_during_the_shake_lets_it_end() {
    for minor in [0, PROJECTS_MINOR] {
        let mut h = harness(minor);
        let mut view = small_window();
        refuse_split(&mut h, &mut view);
        h.app.disconnected();
        assert!(h.app.pending.animation_at.is_some(), "1.{minor}: the next step stays armed");
        assert_eq!(run_to_the_end(&mut h, &mut view), 3, "1.{minor}: and the shake ends");
    }
}
