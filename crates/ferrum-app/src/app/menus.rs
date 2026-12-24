//! The menu bar of macOS (`crate::menu`): when it is there, and what its items do.

use super::App;

#[cfg(target_os = "macos")]
impl App {
    /// Puts the menu bar in place, once the app runs.
    pub(super) fn start_menu(&mut self) {
        self.menu.show(&self.keymap());
    }

    /// The menu bar follows the shortcuts.
    pub(super) fn show_menu(&mut self) {
        if self.menu.is_shown() {
            self.start_menu();
        }
    }

    /// `item` was chosen, with the pointer or by its keys: it is for the window in hand.
    pub(super) fn menu_item(&mut self, item: crate::menu::Item) {
        use ferrum_ui::{Action, Command, UiEvent};
        let press = item.press(&self.keymap());
        let Some(window) = &mut self.window else { return };
        let is_quit = item.command() == Some(Command::Quit) && !window.view.is_capturing_keys();
        match (press, item.command()) {
            _ if is_quit => self.actions.push(Action::Command(Command::Quit)),
            (Some(press), _) => window.view.handle(&UiEvent::Key(press), &mut self.actions),
            (None, Some(command)) => window.view.command(command, &mut self.actions),
            (None, None) => {}
        }
        window.window.request_redraw();
    }

    fn keymap(&self) -> ferrum_ui::Keymap {
        ferrum_ui::Keymap::new(ferrum_ui::layout::Platform::Mac, &self.keybindings)
    }
}

#[cfg(not(target_os = "macos"))]
impl App {
    /// There is no menu bar.
    #[allow(clippy::unused_self, reason = "it does something on macOS")]
    pub(super) fn show_menu(&mut self) {}
}
