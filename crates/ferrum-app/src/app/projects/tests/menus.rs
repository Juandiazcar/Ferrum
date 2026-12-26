//! The menu bar of macOS over the window in hand, with neither a display nor the system's calls.

use ferrum_platform::secure_input::{SecureEventInput, SecureInput};

use super::seen::{open, settle};
use super::windows::three;
use super::*;
use crate::menu::{Item, MenuBar};

/// The system's secure input, the real one being shared by all processes.
#[derive(Debug)]
struct System {
    refuses: bool,
}

impl SecureEventInput for System {
    fn enable(&mut self) -> bool {
        !self.refuses
    }

    fn disable(&mut self) -> bool {
        true
    }
}

/// `docs/11` §3: off by default, and held only while a window of Ferrum has the keyboard.
#[test]
fn the_secure_entry_is_held_only_when_wanted_in_front() {
    let mut h = three(Settings::default());
    let asked = open(&mut h.app);
    h.app.desktop.secure.input = SecureInput::with(Box::new(System { refuses: false }));
    let is_held = |h: &mut Harness| {
        h.app.settle_menu();
        h.app.desktop.secure.input.is_held()
    };
    assert!(!is_held(&mut h), "off by default");
    h.app.menu_item(Item::SecureEntry);
    assert!(is_held(&mut h));
    asked.is_behind.set(true);
    assert!(!is_held(&mut h), "the keyboard went elsewhere");
    asked.is_behind.set(false);
    assert!(is_held(&mut h), "and came back");
    h.app.menu_item(Item::SecureEntry);
    assert!(!is_held(&mut h));
}

/// The check mark tells what is held, whatever a click made of it.
#[test]
fn the_secure_entry_is_checked_only_while_it_is_on() {
    for refuses in [false, true] {
        let mut h = three(Settings::default());
        let _asked = open(&mut h.app);
        h.app.desktop.secure.input = SecureInput::with(Box::new(System { refuses }));
        h.app.desktop.menu = MenuBar::unseen();
        h.app.settle_menu();
        h.app.desktop.menu.secure_entry().set_checked(true); // the click
        h.app.menu_item(Item::SecureEntry);
        h.app.settle_menu();
        assert_eq!(h.app.desktop.menu.secure_entry().is_checked(), !refuses, "{refuses}");
        assert_eq!(h.app.desktop.secure.input.is_held(), !refuses, "{refuses}");
    }
}

/// Every item acts on the window in hand, and the bar follows what it holds.
#[test]
fn the_items_of_the_menu_bar_reach_the_window() {
    let mut h = three(Settings::default());
    let asked = open(&mut h.app);
    settle(&mut h);
    h.app.desktop.menu = MenuBar::unseen();
    h.app.settle_menu();
    let look = |h: &Harness| h.app.desktop.menu.look().unwrap().to_string();
    assert!(look(&h).contains("Item SelectAll enabled=false"), "{}", look(&h));

    h.app.menu_item(Item::Minimize);
    h.app.run_own_actions();
    assert_eq!(asked.minimized.get(), 1);
    h.app.menu_item(Item::Paste);
    let board = ferrum_proto::ClipboardTarget::Clipboard;
    let paste = Action::Paste { session: SessionId(1), board };
    assert!(h.app.actions.contains(&paste), "{:?}", h.app.actions);
    h.app.actions.clear();

    let view = &mut h.app.window.as_mut().unwrap().view;
    view.open_new_project();
    view.handle(&UiEvent::Key(KeyEvent::typed("x", Modifiers::NONE)), &mut Vec::new());
    h.app.settle_menu();
    assert!(look(&h).contains("Item SelectAll enabled=true"), "{}", look(&h));
    h.app.menu_item(Item::SelectAll);
    h.app.menu_item(Item::Copy);
    let copied = Action::CopyText("x".into());
    assert!(h.app.actions.contains(&copied), "{:?}", h.app.actions);
}
