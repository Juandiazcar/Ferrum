//! The menu bar of macOS (`docs/11` §3: About, Settings, Secure Keyboard Entry, Hide, Quit and an
//! Edit menu; the rest is in the command palette). An item does what it says, whatever is open in
//! the window; one with nothing to act on is disabled.
//!
//! It shows the shortcuts in force, and the system takes the keys of an item before a window sees
//! them. So the items have no keys while every key is for the window: the program's in
//! pass-through (`docs/09` §7), or a shortcut that is being chosen.

use std::sync::Arc;

use ferrum_ui::input::{Key, KeyEvent, Modifiers, NamedKey};
use ferrum_ui::strings::menu as text;
use ferrum_ui::{Action, Command, Edit, Keymap, WindowView};
use muda::accelerator::{self, KeyAccelerator};
use muda::{
    AboutMetadata, CheckMenuItem, IsMenuItem, Menu, MenuEvent, MenuItem, PredefinedMenuItem,
    Submenu,
};
use winit::event_loop::EventLoopProxy;

use crate::app::UserEvent;

/// An item that Ferrum acts on; the system does the others.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Item {
    Settings,
    Hide,
    HideOthers,
    Quit,
    Copy,
    Paste,
    SelectAll,
    Minimize,
    /// It has a check mark and no keys.
    SecureEntry,
}

/// The items with keys.
const KEYED: [Item; 8] = [
    Item::Settings,
    Item::Hide,
    Item::HideOthers,
    Item::Quit,
    Item::Copy,
    Item::Paste,
    Item::SelectAll,
    Item::Minimize,
];

/// What has the keyboard.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Front {
    /// The window in hand.
    Window,
    /// The *About* panel, another app or nothing.
    Other,
}

/// Whether the user wants the keystrokes kept from other apps.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) enum Entry {
    Secure,
    #[default]
    Plain,
}

impl Item {
    fn title(self) -> &'static str {
        match self {
            Self::Settings => text::SETTINGS,
            Self::Hide => text::HIDE,
            Self::HideOthers => text::HIDE_OTHERS,
            Self::Quit => text::QUIT,
            Self::Copy => text::COPY,
            Self::Paste => text::PASTE,
            Self::SelectAll => text::SELECT_ALL,
            Self::Minimize => text::MINIMIZE,
            Self::SecureEntry => text::SECURE_ENTRY,
        }
    }

    fn of(id: &str) -> Option<Self> {
        KEYED.into_iter().chain([Self::SecureEntry]).find(|item| item.title() == id)
    }

    /// Its keys: those of its command, or the system's, which a shortcut of the user may have.
    fn press(self, shortcuts: &Keymap) -> Option<KeyEvent<'static>> {
        let system = |key, modifiers| {
            Some(KeyEvent::press(Key::Char(key), modifiers))
                .filter(|press| shortcuts.lookup(press).is_none())
        };
        match self {
            Self::Settings => shortcuts.press_for(Command::Settings),
            Self::Quit => shortcuts.press_for(Command::Quit),
            Self::Copy => shortcuts.press_for(Command::Copy),
            Self::Paste => shortcuts.press_for(Command::Paste),
            Self::Minimize => shortcuts.press_for(Command::MinimizeWindow),
            Self::Hide => system('h', Modifiers::SUPER),
            Self::HideOthers => system('h', Modifiers::SUPER.with(Modifiers::ALT)),
            Self::SelectAll => system('a', Modifiers::SUPER),
            Self::SecureEntry => None,
        }
    }

    fn edit(self) -> Option<Edit> {
        match self {
            Self::Copy => Some(Edit::Copy),
            Self::Paste => Some(Edit::Paste),
            Self::SelectAll => Some(Edit::SelectAll),
            _ => None,
        }
    }

    /// Whether it has something to act on.
    fn is_enabled(self, view: &mut WindowView, front: Front) -> bool {
        match (self.edit(), self) {
            (Some(edit), _) => front == Front::Window && view.can_edit(edit),
            (None, Self::Minimize) => front == Front::Window,
            _ => true,
        }
    }

    /// Does what it says in the window of `view`.
    pub(crate) fn act(self, view: &mut WindowView, front: Front, out: &mut Vec<Action>) {
        if !self.is_enabled(view, front) {
            return; // the keyboard went elsewhere meanwhile
        }
        match (self.edit(), self) {
            (Some(edit), _) => view.edit(edit, out),
            (None, Self::Minimize) => out.push(Action::Minimize),
            _ => {}
        }
        out.push(Action::Redraw);
    }
}

/// How the menu bar looks.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Look {
    /// The keys of each item of [`KEYED`] and whether it can be chosen.
    items: [(Option<KeyEvent<'static>>, bool); KEYED.len()],
    entry: Entry,
}

impl Look {
    /// With the window of `view` in hand.
    pub(crate) fn of(view: &mut WindowView, front: Front, entry: Entry) -> Self {
        let has_keys = front == Front::Other || !view.takes_every_key();
        let items = KEYED.map(|item| {
            let press = item.press(view.keymap()).filter(|_| has_keys);
            (press, item.is_enabled(view, front))
        });
        Self { items, entry }
    }
}

/// Each item with its keys, for a test script.
impl std::fmt::Display for Look {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        for (item, (press, is_enabled)) in KEYED.iter().zip(&self.items) {
            let keys = press.map(|press| (press.modifiers, press.key));
            writeln!(f, "Item {item:?} enabled={is_enabled} keys={keys:?}")?;
        }
        writeln!(f, "Entry {:?}", self.entry)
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

/// The menu bar in place, while the system shows it.
#[derive(Default)]
pub(crate) struct MenuBar {
    /// It was tried, whatever came of it.
    was_made: bool,
    shown: Option<Shown>,
}

struct Shown {
    /// `None` in tests: only the main thread can make one.
    _menu: Option<Menu>,
    /// Those of [`KEYED`].
    items: [MenuItem; KEYED.len()],
    secure_entry: CheckMenuItem,
    look: Option<Look>,
}

/// When the menu bar was made.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Made {
    Now,
    Before,
}

impl MenuBar {
    /// Puts the menu bar in place, the first time: after the first frame, since making it takes
    /// longer than one (`NFR-PERF-05`). Without one the app still works, by its own keys and the
    /// palette.
    pub(crate) fn show(&mut self) -> Made {
        if std::mem::replace(&mut self.was_made, true) {
            return Made::Before;
        }
        match Shown::new() {
            Ok(shown) => self.shown = Some(shown),
            Err(error) => tracing::warn!(%error, "the menu bar could not be made"),
        }
        Made::Now
    }

    /// Makes it look like `look`.
    pub(crate) fn update(&mut self, look: Look) {
        let Some(shown) = &mut self.shown else { return };
        // `muda` ticks the item at a click, also when the system then refuses: `look` cannot tell.
        let is_secure = look.entry == Entry::Secure;
        if shown.secure_entry.is_checked() != is_secure {
            shown.secure_entry.set_checked(is_secure);
        }
        if shown.look.as_ref() == Some(&look) {
            return;
        }
        for (item, (press, is_enabled)) in shown.items.iter().zip(&look.items) {
            item.set_enabled(*is_enabled);
            if let Err(error) = item.set_key_accelerator(press.as_ref().and_then(accelerator)) {
                tracing::warn!(%error, "an item of the menu bar has no keys");
            }
        }
        shown.look = Some(look);
    }

    /// How it looks; `None` without one.
    pub(crate) fn look(&self) -> Option<&Look> {
        self.shown.as_ref()?.look.as_ref()
    }
}

impl Shown {
    fn new() -> muda::Result<Self> {
        let shown = Self::unseen();
        let menu = menu(&shown.items, &shown.secure_entry)?;
        menu.init_for_nsapp();
        Ok(Self { _menu: Some(menu), ..shown })
    }

    /// The items, in no menu yet.
    fn unseen() -> Self {
        let items = KEYED.map(|item| MenuItem::with_id(item.title(), item.title(), true, None));
        let title = Item::SecureEntry.title();
        let secure_entry = CheckMenuItem::with_id(title, title, true, false, None);
        Self { _menu: None, items, secure_entry, look: None }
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

fn menu(items: &[MenuItem; KEYED.len()], secure_entry: &CheckMenuItem) -> muda::Result<Menu> {
    let about = AboutMetadata {
        name: Some(text::APP.into()),
        version: Some(env!("CARGO_PKG_VERSION").into()),
        ..AboutMetadata::default()
    };
    let line = PredefinedMenuItem::separator;
    let [settings, hide, hide_others, quit, copy, paste, select_all, minimize] = items;
    let app: [&dyn IsMenuItem; 10] = [
        &PredefinedMenuItem::about(Some(text::ABOUT), Some(about)),
        &line(),
        settings,
        secure_entry,
        &line(),
        hide,
        hide_others,
        &PredefinedMenuItem::show_all(Some(text::SHOW_ALL)),
        &line(),
        quit,
    ];
    let app = Submenu::with_items(text::APP, true, &app)?;
    let edit = Submenu::with_items(text::EDIT, true, &[copy, paste, select_all])?;
    let window = Submenu::with_items(text::WINDOW, true, &[minimize])?;
    Menu::with_items(&[&app, &edit, &window])
}

#[cfg(test)]
#[path = "menu/tests.rs"]
mod tests;
