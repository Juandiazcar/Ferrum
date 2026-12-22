//! Shortcuts to commands (`FR-UI-014`, `docs/09` §7): the default chords of [`COMMANDS`] for the
//! platform family, changed by the user's `keybindings.toml` entries, looked up for each key
//! press before the key goes to the terminal.

use ferrum_config::{Chord, Keybindings};

use crate::action::{COMMANDS, Command};
use crate::input::{Key, KeyEvent, KeyState, MAX_F, Modifiers, NamedKey};
use crate::layout::Platform;

/// A chord in the form key events are compared with.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
struct Binding {
    modifiers: Modifiers,
    key: BoundKey,
    command: Command,
}

/// The key of a chord.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
enum BoundKey {
    Char(char),
    Named(NamedKey),
}

/// The shortcuts in force.
#[derive(Debug, Clone, Default)]
pub struct Keymap {
    bindings: Vec<Binding>,
}

impl Keymap {
    /// The defaults of `platform` with the user's changes applied (a later entry for the same
    /// action wins; an entry without keys unbinds). Entries naming unknown actions or keys are
    /// skipped: a newer Ferrum's file must still load (`docs/02` §8, forward compatibility).
    pub fn new(platform: Platform, user: &Keybindings) -> Self {
        let mut chords: Vec<(Command, Option<Chord>)> = COMMANDS
            .iter()
            .map(|info| {
                let text = match platform {
                    Platform::Mac => info.chord_mac,
                    Platform::Other => info.chord,
                };
                (info.command, Chord::parse(text))
            })
            .collect();
        for binding in &user.bindings {
            let name = binding.action.as_str();
            let Some(info) = COMMANDS.iter().find(|info| info.name == name) else { continue };
            if let Some(entry) = chords.iter_mut().find(|(command, _)| *command == info.command) {
                entry.1.clone_from(&binding.keys);
            }
        }
        let bindings = chords
            .into_iter()
            .filter_map(|(command, chord)| {
                let chord = chord?;
                let Some(key) = bound_key(chord.key()) else {
                    // A chord `ferrum-config` accepts but no key event can match: say so.
                    tracing::warn!(
                        ?command,
                        "a shortcut names a key Ferrum does not know; unbound"
                    );
                    return None;
                };
                Some(Binding { modifiers: modifiers(&chord), key, command })
            })
            .collect();
        Self { bindings }
    }

    /// The command `event` triggers, if any. Only presses and repeats trigger. Tried in order:
    /// the key with the modifiers held; a symbol key that needs Shift on the user's layout (`+`
    /// on `=`) without Shift, as the key and as the typed symbol (so `Ctrl++` and `Ctrl+=` both
    /// work); the US-layout key at the same position, so shortcuts work on Cyrillic, Greek or
    /// Hebrew layouts.
    pub fn lookup(&self, event: &KeyEvent<'_>) -> Option<Command> {
        if event.state == KeyState::Released {
            return None;
        }
        let held = event.modifiers;
        let unshifted = held.without(Modifiers::SHIFT);
        let key = match event.key {
            Key::Char(ch) => BoundKey::Char(ch.to_ascii_lowercase()),
            Key::Named(named) => BoundKey::Named(named),
        };
        let typed = event.printable_text().and_then(single_char).map(BoundKey::Char);
        let base = event.base.map(|ch| BoundKey::Char(ch.to_ascii_lowercase()));
        let shifted_symbol = |key: BoundKey| {
            let symbol = matches!(key, BoundKey::Char(ch) if !ch.is_alphanumeric());
            (symbol && held.contains(Modifiers::SHIFT)).then_some((key, unshifted))
        };
        let candidates = [
            Some((key, held)),
            shifted_symbol(key),
            typed.and_then(shifted_symbol),
            base.map(|base| (base, held)),
            base.and_then(shifted_symbol),
        ];
        candidates.into_iter().flatten().find_map(|(key, mods)| self.find(key, mods))
    }

    fn find(&self, key: BoundKey, modifiers: Modifiers) -> Option<Command> {
        self.bindings
            .iter()
            .find(|binding| binding.key == key && binding.modifiers == modifiers)
            .map(|binding| binding.command)
    }

    /// Whether `command` has a chord.
    pub fn is_bound(&self, command: Command) -> bool {
        self.bindings.iter().any(|binding| binding.command == command)
    }
}

fn modifiers(chord: &Chord) -> Modifiers {
    let bits = chord.modifiers();
    [
        (Chord::CTRL, Modifiers::CTRL),
        (Chord::ALT, Modifiers::ALT),
        (Chord::SHIFT, Modifiers::SHIFT),
        (Chord::SUPER, Modifiers::SUPER),
    ]
    .into_iter()
    .filter(|(bit, _)| bits & bit != 0)
    .fold(Modifiers::NONE, |mods, (_, modifier)| mods.with(modifier))
}

/// Key names of chords (case-insensitive), as `ferrum_config::Chord` writes them.
const NAMED: &[(&str, NamedKey)] = &[
    ("enter", NamedKey::Enter),
    ("return", NamedKey::Enter),
    ("tab", NamedKey::Tab),
    ("backspace", NamedKey::Backspace),
    ("esc", NamedKey::Escape),
    ("escape", NamedKey::Escape),
    ("insert", NamedKey::Insert),
    ("delete", NamedKey::Delete),
    ("home", NamedKey::Home),
    ("end", NamedKey::End),
    ("pageup", NamedKey::PageUp),
    ("pagedown", NamedKey::PageDown),
    ("up", NamedKey::Up),
    ("down", NamedKey::Down),
    ("left", NamedKey::Left),
    ("right", NamedKey::Right),
    ("begin", NamedKey::Begin),
    ("capslock", NamedKey::CapsLock),
    ("scrolllock", NamedKey::ScrollLock),
    ("numlock", NamedKey::NumLock),
    ("printscreen", NamedKey::PrintScreen),
    ("pause", NamedKey::Pause),
    ("menu", NamedKey::Menu),
];

/// Names of character keys a chord may spell out (case-insensitive).
const SYMBOLS: &[(&str, char)] = &[("space", ' '), ("plus", '+'), ("minus", '-')];

/// The key press that `chord` names (for scripted input, `ferrum-app`'s test script), `None`
/// for a key name the keymap does not know.
pub fn press_of(chord: &Chord) -> Option<KeyEvent<'static>> {
    let key = match bound_key(chord.key())? {
        BoundKey::Char(ch) => Key::Char(ch),
        BoundKey::Named(named) => Key::Named(named),
    };
    Some(KeyEvent::press(key, modifiers(chord)))
}

/// The only character of `text`, if it is one character.
fn single_char(text: &str) -> Option<char> {
    let mut chars = text.chars();
    let ch = chars.next()?;
    chars.next().is_none().then_some(ch.to_ascii_lowercase())
}

fn bound_key(name: &str) -> Option<BoundKey> {
    let lower = name.to_ascii_lowercase();
    if let Some((_, key)) = NAMED.iter().find(|(text, _)| *text == lower) {
        return Some(BoundKey::Named(*key));
    }
    if let Some((_, ch)) = SYMBOLS.iter().find(|(text, _)| *text == lower) {
        return Some(BoundKey::Char(*ch));
    }
    if let Some(number) = lower.strip_prefix('f').and_then(|n| n.parse::<u8>().ok()) {
        return (1..=MAX_F).contains(&number).then_some(BoundKey::Named(NamedKey::F(number)));
    }
    let mut chars = lower.chars();
    match (chars.next(), chars.next()) {
        (Some(ch), None) => Some(BoundKey::Char(ch)),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::action::CommandInfo;
    use ferrum_config::{ActionName, Binding as UserBinding};

    fn press(key: Key, mods: Modifiers) -> KeyEvent<'static> {
        KeyEvent::press(key, mods)
    }

    #[test]
    fn every_default_chord_parses_and_names_are_unique() {
        for info in COMMANDS {
            for chord in [info.chord, info.chord_mac].into_iter().filter(|c| !c.is_empty()) {
                let parsed = Chord::parse(chord).unwrap_or_else(|| panic!("{chord}"));
                assert!(bound_key(parsed.key()).is_some(), "{}", info.name);
            }
            assert!(ActionName::try_from(info.name.to_owned()).is_ok(), "{}", info.name);
            assert_eq!(COMMANDS.iter().filter(|other| other.name == info.name).count(), 1);
        }
    }

    /// `docs/09` §7: every shortcut reaches its own command, and on Linux and Windows a letter is
    /// never taken from the program with less than `Ctrl+Shift`.
    #[test]
    fn no_two_default_chords_of_a_platform_collide() {
        for (platform, chord_of) in [
            (Platform::Other, (|info| info.chord) as fn(&CommandInfo) -> &'static str),
            (Platform::Mac, |info| info.chord_mac),
        ] {
            let keymap = Keymap::new(platform, &Keybindings::default());
            for info in COMMANDS.iter().filter(|info| !chord_of(info).is_empty()) {
                let event = press_of(&Chord::parse(chord_of(info)).unwrap()).unwrap();
                let found = keymap.lookup(&press(event.key, event.modifiers));
                assert_eq!(found, Some(info.command), "{platform:?} {}", chord_of(info));
            }
        }
        for command in [
            Command::FindNext,
            Command::FindPrevious,
            Command::FindCase,
            Command::FindRegex,
            Command::ScrollToBottom,
        ] {
            let info = COMMANDS.iter().find(|info| info.command == command).unwrap();
            assert!(info.chord.starts_with("Ctrl+Shift+"), "{}", info.chord);
        }
    }

    #[test]
    fn chords_name_key_presses() {
        let press = press_of(&Chord::parse("Ctrl+Shift+T").unwrap()).unwrap();
        assert_eq!(press.key, Key::Char('t'));
        assert_eq!(press.modifiers, Modifiers::CTRL.with(Modifiers::SHIFT));
        let enter = press_of(&Chord::parse("Enter").unwrap()).unwrap();
        assert_eq!(enter.key, Key::Named(NamedKey::Enter));
    }

    #[test]
    fn shortcuts_work_on_other_layouts_and_with_symbol_chords() {
        let other = Keymap::new(Platform::Other, &Keybindings::default());
        let ctrl_shift = Modifiers::CTRL.with(Modifiers::SHIFT);
        let cyrillic = KeyEvent { base: Some('t'), ..KeyEvent::typed("Т", ctrl_shift) };
        assert_eq!(other.lookup(&cyrillic), Some(Command::NewSession));
        let mut user = Keybindings::default();
        user.bindings = vec![
            UserBinding::new(
                ActionName::try_from("font_bigger".to_owned()).unwrap(),
                Chord::parse("Ctrl++"),
            ),
            UserBinding::new(
                ActionName::try_from("font_smaller".to_owned()).unwrap(),
                Chord::parse("Ctrl+Minus"),
            ),
            UserBinding::new(
                ActionName::try_from("zoom_pane".to_owned()).unwrap(),
                Chord::parse("Ctrl+Hyperspace"),
            ),
        ];
        let keymap = Keymap::new(Platform::Other, &user);
        let plus = KeyEvent { key: Key::Char('='), ..KeyEvent::typed("+", ctrl_shift) };
        assert_eq!(keymap.lookup(&plus), Some(Command::FontBigger));
        assert_eq!(
            keymap.lookup(&KeyEvent::typed("-", Modifiers::CTRL)),
            Some(Command::FontSmaller)
        );
        assert!(!keymap.is_bound(Command::ZoomPane), "an unknown key name is unbound (and logged)");
        let alt_space = press(Key::Char(' '), Modifiers::ALT);
        assert_eq!(other.lookup(&alt_space), Some(Command::WindowMenu));
        let mac = Keymap::new(Platform::Mac, &Keybindings::default());
        assert_eq!(mac.lookup(&alt_space), None, "docs/09 §1.1: Windows/Linux only");
        let quick = press(Key::Char('p'), Modifiers::CTRL);
        assert_eq!(other.lookup(&quick), Some(Command::QuickSwitch), "FR-PROJ-006: Ctrl/Cmd+P");
    }

    #[test]
    fn defaults_differ_per_platform() {
        let other = Keymap::new(Platform::Other, &Keybindings::default());
        let mac = Keymap::new(Platform::Mac, &Keybindings::default());
        let ctrl_shift = Modifiers::CTRL.with(Modifiers::SHIFT);
        assert_eq!(other.lookup(&press(Key::Char('t'), ctrl_shift)), Some(Command::NewSession));
        assert_eq!(mac.lookup(&press(Key::Char('t'), Modifiers::SUPER)), Some(Command::NewSession));
        assert_eq!(
            other.lookup(&press(Key::Char('t'), Modifiers::CTRL)),
            None,
            "Ctrl+T is the shell's"
        );
        let f11 = press(Key::Named(NamedKey::F(11)), Modifiers::NONE);
        assert_eq!(other.lookup(&f11), Some(Command::ToggleFullscreen));
        assert_eq!(
            other.lookup(&press(Key::Char('3'), Modifiers::ALT)),
            Some(Command::GoToSession(3))
        );
        let tab = press(Key::Named(NamedKey::Tab), ctrl_shift);
        assert_eq!(mac.lookup(&tab), Some(Command::PreviousSession));
    }

    #[test]
    fn shifted_symbols_match_and_releases_do_not() {
        let keymap = Keymap::new(Platform::Other, &Keybindings::default());
        let plus = press(Key::Char('='), Modifiers::CTRL.with(Modifiers::SHIFT));
        assert_eq!(keymap.lookup(&plus), Some(Command::FontBigger));
        let release =
            KeyEvent { state: KeyState::Released, ..press(Key::Char('='), Modifiers::CTRL) };
        assert_eq!(keymap.lookup(&release), None);
    }

    #[test]
    fn user_entries_rebind_and_unbind() {
        let mut user = Keybindings::default();
        user.bindings = vec![
            UserBinding::new(
                ActionName::try_from("new_session".to_owned()).unwrap(),
                Chord::parse("Ctrl+Alt+N"),
            ),
            UserBinding::new(ActionName::try_from("toggle_sidebar".to_owned()).unwrap(), None),
            UserBinding::new(
                ActionName::try_from("from_the_future".to_owned()).unwrap(),
                Chord::parse("F9"),
            ),
        ];
        let keymap = Keymap::new(Platform::Other, &user);
        let ctrl_alt = Modifiers::CTRL.with(Modifiers::ALT);
        assert_eq!(keymap.lookup(&press(Key::Char('n'), ctrl_alt)), Some(Command::NewSession));
        let old = press(Key::Char('t'), Modifiers::CTRL.with(Modifiers::SHIFT));
        assert_eq!(keymap.lookup(&old), None);
        assert!(!keymap.is_bound(Command::ToggleSidebar));
        assert!(keymap.is_bound(Command::NewSession));
    }
}
