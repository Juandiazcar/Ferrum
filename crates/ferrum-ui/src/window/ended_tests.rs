//! Sessions with no program without a window (`FR-SESS-006`, `docs/09` §12), and the dots of the
//! ones that run a command (`FR-UI-015`).

use std::time::{Duration, Instant};

use super::pane_tests::{Pane, press, side_by_side};
use super::*;
use crate::action::{Command, Wake};
use crate::input::{Key, KeyEvent, NamedKey};
use crate::model::{SessionEntry, SessionState, StartFailure};
use crate::widgets::ended::EndedButton;

const SIZE: (u32, u32) = (1_000, 700);
const FIRST: SessionId = SessionId(1);

/// Changes the first session of the model.
fn change(pane: &mut Pane, edit: impl FnOnce(&mut SessionEntry)) -> Vec<Action> {
    let mut model = pane.view.model().clone();
    edit(&mut model.projects[0].sessions[0]);
    pane.view.set_model(model);
    let mut out = Vec::new();
    pane.view.prepare(&pane.glyphs, &mut out).unwrap();
    out
}

fn exit(entry: &mut SessionEntry) {
    (entry.state, entry.chips.exit_code) = (SessionState::Exited, Some(3));
}

/// Presses the middle of `button` on the card of the first session.
fn click(pane: &mut Pane, button: EndedButton) -> Vec<Action> {
    let area = pane.frame(1).rect;
    let points = (area.y..area.bottom())
        .step_by(4)
        .flat_map(|y| (area.x..area.right()).step_by(4).map(move |x| Point::new(x, y)));
    let card = &pane.view.ended.cards[0];
    let at = points.into_iter().find(|p| card.hit(*p) == Some((FIRST, button))).unwrap();
    let mut out = pane.event(&UiEvent::PointerMoved(at));
    out.extend(pane.button(at, ButtonState::Pressed, Instant::now()));
    out.extend(pane.button(at, ButtonState::Released, Instant::now()));
    out
}

#[test]
fn an_ended_session_has_a_card_under_its_rows_to_restart_or_close_it() {
    let mut pane = Pane::new(SIZE, Some(side_by_side()));
    let rows = |pane: &Pane| pane.view.pane_view(FIRST).unwrap().grid_size().unwrap().rows;
    let before = rows(&pane);
    assert_eq!(pane.command(Command::RestartSession).iter().find(|a| is_restart(a)), None);
    let out = change(&mut pane, exit);
    let attached = |out: &[Action]| {
        out.iter().any(|a| matches!(a, Action::AttachSession { session, .. } if *session == FIRST))
    };
    assert!(attached(&out), "its rows come again in the dimmed colors");
    assert!(rows(&pane) < before, "the card covers no row");
    assert!(click(&mut pane, EndedButton::Restart).contains(&Action::RestartSession(FIRST)));
    assert!(click(&mut pane, EndedButton::Close).contains(&Action::CloseSession(FIRST)));
    let out = pane.event(&UiEvent::Key(press(Command::RestartSession)));
    assert!(out.contains(&Action::RestartSession(FIRST)), "by keyboard");
    let out = change(&mut pane, |entry| {
        (entry.state, entry.chips.exit_code) = (SessionState::Running, None);
    });
    assert!(attached(&out), "and in the normal colors once it runs");
    assert_eq!(rows(&pane), before);
}

fn is_restart(action: &Action) -> bool {
    matches!(action, Action::RestartSession(_))
}

#[test]
fn a_shell_that_did_not_start_offers_its_profile_and_another_try() {
    let mut pane = Pane::new(SIZE, None);
    let _attached = change(&mut pane, |entry| {
        entry.state = SessionState::Exited;
        let (reason, command) = ("not found".to_owned(), "fihs -l".to_owned());
        entry.details.start_failure = Some(StartFailure { reason, command });
    });
    assert!(click(&mut pane, EndedButton::EditProfile).contains(&Action::EditProfile(FIRST)));
    assert!(click(&mut pane, EndedButton::Restart).contains(&Action::RestartSession(FIRST)));
    pane.view.focus_chrome();
    let back = KeyEvent::press(Key::Named(NamedKey::Tab), Modifiers::SHIFT);
    let _moved = pane.event(&UiEvent::Key(back));
    let focus = pane.view.chrome_focus();
    assert_eq!(focus, Some(FocusStop::Ended((FIRST, EndedButton::Restart))), "the last stop");
    let enter = KeyEvent::press(Key::Named(NamedKey::Enter), Modifiers::NONE);
    assert!(pane.event(&UiEvent::Key(enter)).contains(&Action::RestartSession(FIRST)));
    let _running = change(&mut pane, |entry| {
        entry.state = SessionState::Running;
        entry.details.start_failure = None;
    });
    assert_eq!(pane.view.chrome_focus(), None, "the keyboard is the terminal's again");
}

#[test]
fn the_settings_open_at_the_profile_or_the_list() {
    let mut pane = Pane::new(SIZE, None);
    let (settings, keys) = (Settings::default(), ferrum_config::Keybindings::default());
    pane.view.open_profile((&settings, &keys), Some("gone"), &mut Vec::new());
    assert!(pane.view.is_in_settings());
}

#[test]
#[cfg(not(miri))] // tiny-skia, as the other paint tests
fn the_card_is_painted_and_goes_with_the_restart() {
    let mut pane = Pane::new(SIZE, None);
    let mut pixels = vec![0; (SIZE.0 * SIZE.1) as usize];
    let mut paint = |pane: &mut Pane| {
        let mut target = ferrum_render::Target::new(&mut pixels, SIZE.0, SIZE.1).unwrap();
        pane.view.paint(&mut pane.glyphs, &mut target, 1);
        let frame = pane.frame(1).rect;
        pixels[((frame.bottom() - 8) * SIZE.0 + frame.x + 6) as usize]
    };
    let running = paint(&mut pane);
    let _attached = change(&mut pane, exit);
    assert_eq!(paint(&mut pane), pane.view.theme.chrome.chrome_bg.pixel());
    let _attached = change(&mut pane, |entry| entry.state = SessionState::Running);
    assert_eq!(paint(&mut pane), running, "what it covered is painted again");
}

#[test]
fn one_timer_beats_the_dots_while_a_command_runs_in_the_focused_window() {
    let ticks = |out: &[Action]| {
        let tick = Action::Wake(Wake::Spinner, Duration::from_secs(1));
        out.iter().filter(|a| **a == tick).count()
    };
    let mut pane = Pane::new(SIZE, None);
    let busy = |entry: &mut SessionEntry| entry.chips.is_busy = true;
    assert_eq!(ticks(&change(&mut pane, busy)), 1);
    let _unfocused = pane.event(&UiEvent::Focus(WindowFocus::Focused));
    let step = |pane: &mut Pane| {
        let mut out = Vec::new();
        pane.view.wake(Wake::Spinner, &mut out);
        pane.view.prepare(&pane.glyphs, &mut out).unwrap();
        ticks(&out)
    };
    let still = pane.view.sidebar.clone();
    assert_eq!(step(&mut pane), 1, "one for the next step");
    assert_ne!(pane.view.sidebar, still, "the dot changed");
    let _unfocused = pane.event(&UiEvent::Focus(WindowFocus::Unfocused));
    assert_eq!(step(&mut pane), 0, "none without the keyboard");
    assert_eq!(pane.view.sidebar, still);
    assert_eq!(ticks(&pane.event(&UiEvent::Focus(WindowFocus::Focused))), 1);
    let _done = change(&mut pane, |entry| entry.chips.is_busy = false);
    assert_eq!(step(&mut pane), 0, "none once it ended");
}

/// `docs/09` §12: the panes stay while the daemon is away and are attached again after.
#[test]
fn the_panes_are_frozen_until_the_daemon_told_its_state_again() {
    let mut pane = Pane::new(SIZE, Some(side_by_side()));
    pane.view.disconnected();
    pane.view.set_model(Model { is_connected: false, ..pane.view.model().clone() });
    let mut out = Vec::new();
    pane.view.prepare(&pane.glyphs, &mut out).unwrap();
    assert!(!out.iter().any(|a| matches!(a, Action::DetachSession(_))), "{out:?}");
    assert!(pane.view.pane_view(FIRST).is_some());
    pane.view.apply(&ferrum_proto::DaemonMessage::Synced, &mut out).unwrap();
    out.clear();
    pane.view.prepare(&pane.glyphs, &mut out).unwrap();
    let attached = out.iter().filter(|a| matches!(a, Action::AttachSession { .. })).count();
    assert_eq!(attached, 2);
}
