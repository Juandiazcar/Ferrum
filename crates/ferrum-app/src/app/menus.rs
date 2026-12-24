//! The menu bar of macOS (`crate::menu`): when it is there, what its items do, and *Secure
//! Keyboard Entry* (`docs/11` §3), which the system holds for Ferrum only while one of its
//! windows has the keyboard. It is off at every launch.

use ferrum_platform::secure_input::SecureInput;
use ferrum_ui::{Action, Command};

use super::App;
use crate::menu::{Entry, Front, Item, Look};

/// See the module.
#[derive(Default)]
pub(super) struct SecureEntry {
    pub(super) wanted: Entry,
    pub(super) input: SecureInput,
}

impl SecureEntry {
    fn toggle(&mut self) {
        self.wanted = match self.wanted {
            Entry::Secure => Entry::Plain,
            Entry::Plain => Entry::Secure,
        };
    }

    /// Holds it or lets go of it, `front` having the keyboard now.
    pub(super) fn follow(&mut self, front: Front) {
        if self.wanted == Entry::Plain || front == Front::Other {
            self.input.release();
        } else if !self.input.hold() {
            self.wanted = Entry::Plain; // the menu shows that it is not on
        }
    }
}

impl App {
    /// The menu bar and the secure entry follow what happened in this turn of the loop.
    pub(super) fn settle_menu(&mut self) {
        let front = self.front();
        self.desktop.secure.follow(front);
        if let Some(window) = &mut self.window {
            let look = Look::of(&mut window.view, front, self.desktop.secure.wanted);
            self.desktop.menu.update(look);
        }
    }

    /// `item` was chosen, with the pointer or by its keys.
    pub(super) fn menu_item(&mut self, item: Item) {
        let front = self.front();
        match item {
            Item::SecureEntry => self.desktop.secure.toggle(),
            Item::Quit => self.actions.push(Action::Command(Command::Quit)),
            Item::Settings => {
                self.actions.push(Action::Command(Command::Settings));
                if let Some(window) = &self.window {
                    window.raise(); // it may be in the Dock, or under the About panel
                }
            }
            item => {
                if let Some(window) = &mut self.window {
                    item.act(&mut window.view, front, &mut self.actions);
                }
            }
        }
    }

    fn front(&self) -> Front {
        let has_focus = self.window.as_ref().is_some_and(|window| window.window.has_focus());
        if has_focus { Front::Window } else { Front::Other }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_secure_entry_is_held_only_when_wanted_in_front() {
        let mut secure = SecureEntry::default();
        secure.follow(Front::Window);
        assert!(!secure.input.is_held(), "off by default");
        secure.toggle();
        secure.follow(Front::Window);
        assert!(secure.input.is_held());
        secure.follow(Front::Other);
        assert!(!secure.input.is_held(), "the keyboard went elsewhere");
        secure.follow(Front::Window);
        assert!(secure.input.is_held(), "and came back");
        secure.toggle();
        secure.follow(Front::Window);
        assert!(!secure.input.is_held());
    }
}
