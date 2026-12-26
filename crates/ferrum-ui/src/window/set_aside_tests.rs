//! The notification of files set aside (`docs/02` §10 "UI notification with path", `docs/09`
//! §12 "Config corrupt").

use std::time::Instant;

use super::ended_tests::SIZE;
use super::pane_tests::{Pane, press, side_by_side};
use super::*;
use crate::action::Command;
use crate::input::{Key, KeyEvent, NamedKey};
use crate::model::SetAsideFile;
use crate::widgets::set_aside::SetAsideCard;

fn file(name: &str) -> SetAsideFile {
    let path = format!("/home/somebody/.config/ferrum/{name}");
    SetAsideFile { path, backup: format!("{name}.bad-1700000000") }
}

fn told(pane: &mut Pane, files: &[SetAsideFile]) {
    let model = Model { set_aside: files.to_vec(), ..pane.view.model().clone() };
    pane.view.set_model(model);
    pane.view.prepare(&pane.glyphs, &mut Vec::new()).unwrap();
}

fn card(pane: &Pane) -> &SetAsideCard {
    pane.view.set_aside.card.as_ref().unwrap()
}

/// What the card of `files` and of the sessions `unspilled` says.
fn of(files: &[SetAsideFile], unspilled: &[String]) -> Vec<String> {
    SetAsideCard::of(files, unspilled).unwrap().lines().map(str::to_owned).collect()
}

/// Presses and releases the middle of the first place where `is_it`, on the card.
fn click(pane: &mut Pane, is_it: impl Fn(Option<Command>) -> bool) -> Vec<Action> {
    let area = card(pane).rect();
    let mut points = (area.y..area.bottom())
        .step_by(4)
        .flat_map(|y| (area.x..area.right()).step_by(4).map(move |x| Point::new(x, y)));
    let at = points.find(|point| is_it(card(pane).hit(*point))).unwrap();
    let mut out = pane.event(&UiEvent::PointerMoved(at));
    out.extend(pane.button(at, ButtonState::Pressed, Instant::now()));
    out.extend(pane.button(at, ButtonState::Released, Instant::now()));
    out
}

#[cfg(not(miri))] // tiny-skia, as the other paint tests
fn painted(pane: &mut Pane, size: (u32, u32), age: u8) -> Vec<u32> {
    let mut pixels = vec![0; (size.0 * size.1) as usize];
    let mut target = ferrum_render::Target::new(&mut pixels, size.0, size.1).unwrap();
    pane.view.paint(&mut pane.glyphs, &mut target, age);
    pixels
}

#[test]
fn it_names_each_file_and_its_backup_up_to_four() {
    let files = ["a", "b", "c", "d", "e", "f"].map(file);
    let lines = |count: usize| of(&files[..count], &[]);
    assert_eq!(SetAsideCard::of(&[], &[]), None);
    assert_eq!(lines(1)[1..], ["/home/somebody/.config/ferrum/a", "kept as a.bad-1700000000"]);
    assert_eq!(lines(4).len(), 9);
    assert_eq!(lines(6).len(), 10);
    assert_eq!(lines(6)[9], "and 2 more");
}

#[test]
#[cfg(not(miri))]
fn the_whole_path_and_backup_are_on_screen_in_any_window() {
    for size in [(1_440, 900), SIZE, (560, 330), (560, 210)] {
        let shown = |path_end: &str, backup_end: &str| {
            let mut pane = Pane::new(size, None);
            let SetAsideFile { path, backup } = file("settings.toml");
            let file = SetAsideFile { path: path + path_end, backup: backup + backup_end };
            told(&mut pane, &[file]);
            let (card, window) = (card(&pane).rect(), pane.view.layout.window);
            assert!(card.right() <= window.right() && card.bottom() <= window.bottom());
            painted(&mut pane, size, 0)
        };
        let both = shown("x", "x");
        assert!(both != shown("y", "x"), "{size:?}: the path");
        assert!(both != shown("x", "y"), "{size:?}: the backup");
    }
}

#[test]
#[cfg(not(miri))]
fn a_dismissed_card_leaves_nothing_behind() {
    let mut pane = Pane::new(SIZE, None);
    let before = painted(&mut pane, SIZE, 0);
    told(&mut pane, &[file("a")]);
    let mut pixels = painted(&mut pane, SIZE, 1);
    let is_shown = pixels != before;
    assert!(is_shown);
    told(&mut pane, &[]);
    let mut target = ferrum_render::Target::new(&mut pixels, SIZE.0, SIZE.1).unwrap();
    pane.view.paint(&mut pane.glyphs, &mut target, 1);
    assert!(pixels == before, "the panes are painted again where it was");
}

/// FR-UI-005: the status bar keeps its items, and a click there is not the card's.
#[test]
#[cfg(not(miri))]
fn the_status_bar_is_not_its_place() {
    let mut pane = Pane::new(SIZE, None);
    let bar = pane.view.layout.status;
    let status = |pane: &mut Pane| painted(pane, SIZE, 0).split_off((bar.y * SIZE.0) as usize);
    let before = status(&mut pane);
    told(&mut pane, &[file("a")]);
    let is_same = status(&mut pane) == before;
    assert!(is_same);
    assert!(card(&pane).rect().bottom() <= bar.y);
    for is_connected in [true, false] {
        let model = Model { is_connected, ..pane.view.model().clone() };
        pane.view.set_model(model);
        let at = Point::new(bar.x + 20, bar.y + 2);
        let out = pane.button(at, ButtonState::Pressed, Instant::now());
        assert!(!out.iter().any(|a| matches!(a, Action::Command(_))), "{out:?}");
    }
}

#[test]
fn its_buttons_are_reached_by_pointer_focus_and_keys_and_the_panes_under_it_are_not() {
    let mut pane = Pane::new(SIZE, Some(side_by_side()));
    let commands = [Command::OpenBackupFolder, Command::DismissNotice];
    for command in commands {
        let out = pane.event(&UiEvent::Key(press(command)));
        assert!(!out.contains(&Action::Command(command)), "the key is the program's");
    }
    told(&mut pane, &[file("a")]);
    for command in commands {
        let is_run = |out: &[Action]| out.contains(&Action::Command(command));
        assert!(is_run(&click(&mut pane, |hit| hit == Some(command))));
        assert!(is_run(&pane.event(&UiEvent::Key(press(command)))), "by its key");
    }
    assert_eq!(pane.view.set_aside.state.pressed, None, "released");
    let out = click(&mut pane, |hit| hit.is_none());
    assert!(!out.iter().any(|a| matches!(a, Action::FocusSession(_) | Action::Select { .. })));

    pane.view.focus_chrome();
    let back = KeyEvent::press(Key::Named(NamedKey::Tab), Modifiers::SHIFT);
    let _moved = pane.event(&UiEvent::Key(back));
    assert_eq!(pane.view.chrome_focus(), Some(FocusStop::SetAside(Command::DismissNotice)));
    let enter = KeyEvent::press(Key::Named(NamedKey::Enter), Modifiers::NONE);
    assert!(pane.event(&UiEvent::Key(enter)).contains(&Action::Command(Command::DismissNotice)));
    told(&mut pane, &[]);
    assert_eq!(pane.view.chrome_focus(), None, "the keyboard is the terminal's again");
}

/// `docs/02` §10: "Spill disabled for that session; oldest lines are dropped; user notified once".
#[test]
fn it_names_the_sessions_without_history_on_disk() {
    let names = ["one", "two", "three", "four", "five"].map(str::to_owned);
    let title = crate::strings::UNSPILLED;
    assert_eq!(of(&[], &names[..2]), [title, "one", "two"]);
    assert_eq!(of(&[], &names)[4..], ["four", "and 1 more"]);
    let both = of(&[file("a")], &names[..1]);
    assert_eq!((both.len(), &both[3..]), (5, &[title.to_owned(), "one".to_owned()][..]));

    let mut pane = Pane::new(SIZE, None);
    let show = |pane: &mut Pane, files: &[SetAsideFile], names: &[String]| {
        let model = Model { unspilled: names.to_vec(), ..pane.view.model().clone() };
        pane.view.set_model(model);
        told(pane, files);
    };
    show(&mut pane, &[file("a")], &names);
    pane.view.set_focus(Some(FocusStop::SetAside(Command::OpenBackupFolder)));
    show(&mut pane, &[], &names);
    assert_eq!(pane.view.chrome_focus(), None, "its button went with the files");
    assert!(card(&pane).buttons().eq([Command::DismissNotice]));
    let run = |pane: &mut Pane, command| {
        pane.event(&UiEvent::Key(press(command))).contains(&Action::Command(command))
    };
    assert!(!run(&mut pane, Command::OpenBackupFolder), "the key is the program's");
    assert!(run(&mut pane, Command::DismissNotice));
    pane.view.set_focus(Some(FocusStop::SetAside(Command::DismissNotice)));
    show(&mut pane, &[], &names[..1]);
    assert!(pane.view.chrome_focus().is_some(), "that button is still there");
    show(&mut pane, &[], &[]);
    assert!(pane.view.set_aside.card.is_none() && pane.view.chrome_focus().is_none());
}

/// Neither the pane under the card nor its scrollbar follows a pointer that is over the card.
#[test]
fn the_pointer_over_it_is_not_the_panes() {
    let mut pane = Pane::new(SIZE, None);
    told(&mut pane, &[file("a")]);
    let viewport = pane.view.terminal().unwrap().grid_size().unwrap();
    let modes = ferrum_proto::Modes::MOUSE_ANY;
    let screen = tests::snapshot(SessionId(1), viewport, modes);
    pane.view.apply(&screen, &mut Vec::new()).unwrap();
    let at = card(&pane).rect();
    let out = pane.event(&UiEvent::PointerMoved(Point::new(at.x + 2, at.y + 2)));
    assert_eq!(out, [Action::SetCursor(crate::CursorIcon::Default)]);
    let out = pane.event(&UiEvent::PointerMoved(Point::new(at.x - 20, at.y + 2)));
    assert!(out.len() > 1, "the program under it hears of the pointer elsewhere: {out:?}");
}
