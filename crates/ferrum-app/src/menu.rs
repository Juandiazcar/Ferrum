//! The menu bar of macOS (`docs/11` §3: About, Settings, Hide, Quit and an Edit menu; the rest is
//! in the command palette). It shows the shortcuts in force. The system takes the keys of a menu
//! item before a window sees them, so an item with a shortcut arrives here instead of the key
//! press and is handed to the window as that press ([`Item::press`]): a text input, a shortcut
//! being chosen and a program that gets every key have it as if there were no menu. *Quit* always
//! quits, for it is also how a program that gets every key is left.
//!
//! `winit`'s own menu is not used: its *Quit* ends the process without asking the app.

use std::sync::Arc;

use ferrum_ui::input::{Key, KeyEvent, Modifiers, NamedKey};
use ferrum_ui::strings::menu as text;
use ferrum_ui::{Command, Keymap};
use muda::accelerator::{self, KeyAccelerator};
use muda::{AboutMetadata, Menu, MenuEvent, MenuItem, PredefinedMenuItem, Submenu};
use winit::event_loop::EventLoopProxy;

use crate::app::UserEvent;

/// An item that Ferrum acts on; the system does the others.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Item {
    Settings,
    Quit,
    Copy,
    Paste,
    SelectAll,
    Minimize,
}

impl Item {
    const ALL: [Self; 6] =
        [Self::Settings, Self::Quit, Self::Copy, Self::Paste, Self::SelectAll, Self::Minimize];

    fn title(self) -> &'static str {
        match self {
            Self::Settings => text::SETTINGS,
            Self::Quit => text::QUIT,
            Self::Copy => text::COPY,
            Self::Paste => text::PASTE,
            Self::SelectAll => text::SELECT_ALL,
            Self::Minimize => text::MINIMIZE,
        }
    }

    /// What it does; *Select All* is not a command but a key of the text inputs.
    pub(crate) fn command(self) -> Option<Command> {
        match self {
            Self::Settings => Some(Command::Settings),
            Self::Quit => Some(Command::Quit),
            Self::Copy => Some(Command::Copy),
            Self::Paste => Some(Command::Paste),
            Self::SelectAll => None,
            Self::Minimize => Some(Command::MinimizeWindow),
        }
    }

    /// The key press it stands for, if it has a shortcut in `shortcuts`.
    pub(crate) fn press(self, shortcuts: &Keymap) -> Option<KeyEvent<'static>> {
        match self.command() {
            Some(command) => shortcuts.press_for(command),
            None => Some(KeyEvent::press(Key::Char('a'), Modifiers::SUPER)),
        }
    }

    fn of(id: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|item| item.title() == id)
    }

    fn native(self, shortcuts: &Keymap) -> muda::Result<MenuItem> {
        let item = MenuItem::with_id(self.title(), self.title(), true, None);
        item.set_key_accelerator(self.press(shortcuts).as_ref().and_then(accelerator))?;
        Ok(item)
    }
}

/// The keys of `press` as the menu shows them; `None` for a key a menu cannot have.
fn accelerator(press: &KeyEvent<'_>) -> Option<KeyAccelerator> {
    let key = match press.key {
        Key::Char(ch) => accelerator::Key::Character(ch.to_string()),
        Key::Named(named) => accelerator::Key::Named(named_key(named)?),
    };
    let modifiers = [
        (Modifiers::SHIFT, accelerator::Modifiers::SHIFT),
        (Modifiers::ALT, accelerator::Modifiers::ALT),
        (Modifiers::CTRL, accelerator::Modifiers::CONTROL),
        (Modifiers::SUPER, accelerator::Modifiers::META),
    ]
    .into_iter()
    .filter(|(held, _)| press.modifiers.contains(*held))
    .fold(accelerator::Modifiers::empty(), |all, (_, modifier)| all | modifier);
    Some(KeyAccelerator::new(modifiers, key))
}

/// The other keys do their work from the window: the menu only does not show them.
fn named_key(key: NamedKey) -> Option<accelerator::NamedKey> {
    use accelerator::NamedKey as N;
    const FUNCTION: [N; 12] =
        [N::F1, N::F2, N::F3, N::F4, N::F5, N::F6, N::F7, N::F8, N::F9, N::F10, N::F11, N::F12];
    Some(match key {
        NamedKey::Enter => N::Enter,
        NamedKey::Tab => N::Tab,
        NamedKey::Backspace => N::Backspace,
        NamedKey::Delete => N::Delete,
        NamedKey::Home => N::Home,
        NamedKey::End => N::End,
        NamedKey::PageUp => N::PageUp,
        NamedKey::PageDown => N::PageDown,
        NamedKey::Up => N::ArrowUp,
        NamedKey::Down => N::ArrowDown,
        NamedKey::Left => N::ArrowLeft,
        NamedKey::Right => N::ArrowRight,
        NamedKey::F(number) => *FUNCTION.get(usize::from(number).checked_sub(1)?)?,
        _ => return None,
    })
}

/// The menu bar in place; it must live as long as the system shows it.
#[derive(Default)]
pub(crate) struct MenuBar(Option<Menu>);

impl MenuBar {
    /// Puts the menu bar in place, or another one after a change of `shortcuts`. Without one the
    /// app still works, by its own keys and the palette.
    pub(crate) fn show(&mut self, shortcuts: &Keymap) {
        match menu(shortcuts) {
            Ok(menu) => {
                menu.init_for_nsapp();
                self.0 = Some(menu);
            }
            Err(error) => tracing::warn!(%error, "the menu bar could not be made"),
        }
    }

    /// Whether [`Self::show`] put one in place.
    pub(crate) fn is_shown(&self) -> bool {
        self.0.is_some()
    }
}

/// Sends the items chosen to the event loop.
pub(crate) fn listen(events: EventLoopProxy<UserEvent>) {
    MenuEvent::set_event_handler(Some(Arc::new(move |event: MenuEvent| {
        if let Some(item) = Item::of(event.id().as_ref()) {
            let _exiting = events.send_event(UserEvent::Menu(item)); // the loop ended: no app
        }
    })));
}

fn menu(shortcuts: &Keymap) -> muda::Result<Menu> {
    let about = AboutMetadata {
        name: Some(text::APP.into()),
        version: Some(env!("CARGO_PKG_VERSION").into()),
        ..AboutMetadata::default()
    };
    let line = PredefinedMenuItem::separator;
    let app = Submenu::with_items(
        text::APP,
        true,
        &[
            &PredefinedMenuItem::about(Some(text::ABOUT), Some(about)),
            &line(),
            &Item::Settings.native(shortcuts)?,
            &line(),
            &PredefinedMenuItem::hide(Some(text::HIDE)),
            &PredefinedMenuItem::hide_others(Some(text::HIDE_OTHERS)),
            &PredefinedMenuItem::show_all(Some(text::SHOW_ALL)),
            &line(),
            &Item::Quit.native(shortcuts)?,
        ],
    )?;
    let edit = Submenu::with_items(
        text::EDIT,
        true,
        &[
            &Item::Copy.native(shortcuts)?,
            &Item::Paste.native(shortcuts)?,
            &Item::SelectAll.native(shortcuts)?,
        ],
    )?;
    let window = Submenu::with_items(text::WINDOW, true, &[&Item::Minimize.native(shortcuts)?])?;
    Menu::with_items(&[&app, &edit, &window])
}

#[cfg(test)]
mod tests {
    use ferrum_config::{ActionName, Binding, Chord, Keybindings};
    use ferrum_ui::layout::Platform;

    use super::*;

    /// What the menu shows for `item`.
    fn shown(item: Item, shortcuts: &Keymap) -> Option<KeyAccelerator> {
        item.press(shortcuts).as_ref().and_then(accelerator)
    }

    #[test]
    fn the_items_show_the_shortcuts_in_force() {
        let keys = Keymap::new(Platform::Mac, &Keybindings::default());
        let expected = ["cmd+,", "cmd+q", "cmd+c", "cmd+v", "cmd+a", "cmd+m"];
        for (item, chord) in Item::ALL.into_iter().zip(expected) {
            assert_eq!(shown(item, &keys), Some(chord.parse().unwrap()), "{item:?}");
            assert_eq!(Item::of(item.title()), Some(item), "the event names it");
        }
        let mut user = Keybindings::default();
        let bind =
            |name: &str, keys| Binding::new(ActionName::try_from(name.to_owned()).unwrap(), keys);
        user.bindings.push(bind("quit", None));
        user.bindings.push(bind("copy", Chord::parse("Ctrl+Shift+F5")));
        let keys = Keymap::new(Platform::Mac, &user);
        assert_eq!(shown(Item::Quit, &keys), None);
        assert_eq!(shown(Item::Copy, &keys), Some("ctrl+shift+f5".parse().unwrap()));
    }
}
