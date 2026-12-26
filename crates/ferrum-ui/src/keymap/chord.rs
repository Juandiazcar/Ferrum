//! Chords as the settings show them and take them from the keyboard (`docs/09` §8 *Keybindings*:
//! "capture widget; conflict detection").

use ferrum_config::Chord;

use super::{BoundKey, Keymap, NAMED, bound_key, fold, modifiers, press_of, single_char};
use crate::action::Command;
use crate::input::{Key, KeyEvent, Modifiers, NamedKey};
use crate::layout::Platform;

/// What a key press is for the capture of a new shortcut.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Captured {
    /// These keys.
    Chord(Chord),
    /// Only a modifier so far, or a key no shortcut can name.
    Waiting,
    /// A key that types: as a shortcut it could never be typed again.
    NeedsModifier,
}

/// The chord `event` presses.
pub(crate) fn capture(event: &KeyEvent<'_>) -> Captured {
    let mods = event.modifiers;
    let strong = [Modifiers::CTRL, Modifiers::ALT, Modifiers::SUPER];
    let is_strong = strong.into_iter().any(|modifier| mods.contains(modifier));
    let (key, is_free) = match event.key {
        Key::Named(named) if named.is_modifier() => return Captured::Waiting,
        Key::Named(named @ NamedKey::F(_)) => (BoundKey::Named(named), true),
        Key::Named(named) => {
            let types = matches!(named, NamedKey::Enter | NamedKey::Tab | NamedKey::Backspace);
            (BoundKey::Named(named), mods.contains(Modifiers::SHIFT) && !types)
        }
        Key::Char(ch) => (BoundKey::Char(fold(ch)), false),
    };
    let Some(name) = key_name(key) else { return Captured::Waiting };
    if !is_strong && !is_free {
        return Captured::NeedsModifier;
    }
    let text = written(mods, &name, Platform::Other);
    Chord::parse(&text).map_or(Captured::Waiting, Captured::Chord)
}

impl Keymap {
    /// The chord of `command` as `platform` shows it.
    pub(crate) fn text_of(&self, command: Command, platform: Platform) -> Option<String> {
        let binding = self.bindings.iter().find(|binding| binding.command == command)?;
        Some(shown(binding.modifiers, &key_name(binding.key)?, platform))
    }

    /// The chord of `command` in words, as a person types it to search.
    pub(crate) fn words_of(&self, command: Command, platform: Platform) -> Option<String> {
        let binding = self.bindings.iter().find(|binding| binding.command == command)?;
        Some(written(binding.modifiers, &key_name(binding.key)?, platform))
    }

    /// The command the keys of `command` run, when it is another one.
    pub(crate) fn runs_instead(&self, command: Command) -> Option<Command> {
        let binding = self.bindings.iter().find(|binding| binding.command == command)?;
        self.find(binding.key, binding.modifiers).filter(|runs| *runs != command)
    }

    /// The command the keys of `chord` run.
    pub(crate) fn owner_of(&self, chord: &Chord) -> Option<Command> {
        self.lookup(&press_of(chord)?)
    }
}

/// `chord` as `platform` shows it.
pub(crate) fn text(chord: &Chord, platform: Platform) -> String {
    let name = bound_key(chord.key()).and_then(key_name);
    shown(modifiers(chord), &name.unwrap_or_else(|| chord.key().to_owned()), platform)
}

/// macOS shows a chord in signs, in the order of its menus; the others in words.
fn shown(mods: Modifiers, key: &str, platform: Platform) -> String {
    if platform == Platform::Other {
        return written(mods, key, platform);
    }
    let held = [
        (Modifiers::CTRL, "⌃"),
        (Modifiers::ALT, "⌥"),
        (Modifiers::SHIFT, "⇧"),
        (Modifiers::SUPER, "⌘"),
    ];
    let held = held.into_iter().filter(|(bit, _)| mods.contains(*bit)).map(|(_, sign)| sign);
    held.chain([key_sign(key)]).collect()
}

/// The sign of macOS for the key named `name`, or the name.
fn key_sign(name: &str) -> &str {
    match name {
        "Enter" => "↩",
        "Tab" => "⇥",
        "Esc" => "⎋",
        "Left" => "←",
        "Right" => "→",
        "Up" => "↑",
        "Down" => "↓",
        "PageUp" => "⇞",
        "PageDown" => "⇟",
        "Home" => "↖",
        "End" => "↘",
        other => other,
    }
}

fn written(mods: Modifiers, key: &str, platform: Platform) -> String {
    let (alt, command) = match platform {
        Platform::Mac => ("Opt", "Cmd"),
        Platform::Other => ("Alt", "Super"),
    };
    let held = [
        (Modifiers::CTRL, "Ctrl"),
        (Modifiers::ALT, alt),
        (Modifiers::SHIFT, "Shift"),
        (Modifiers::SUPER, command),
    ];
    let mut parts: Vec<&str> =
        held.into_iter().filter(|(bit, _)| mods.contains(*bit)).map(|(_, name)| name).collect();
    parts.push(key);
    parts.join("+")
}

/// `words`, a chord as a person types it (`cmd+shift+enter`), in the order of [`written`].
pub(crate) fn in_order(words: &str) -> String {
    const ORDER: [&str; 6] = ["ctrl", "alt", "opt", "shift", "super", "cmd"];
    let mut parts: Vec<&str> = words.split('+').collect();
    let place = |part: &&str| ORDER.iter().position(|name| part.eq_ignore_ascii_case(name));
    parts.sort_by_key(|part| place(part).unwrap_or(ORDER.len())); // stable: `Ctrl++` stays
    parts.join("+")
}

/// The name a chord gives `key`: `T`, `PageUp`, `F5`, `Space`.
fn key_name(key: BoundKey) -> Option<String> {
    match key {
        BoundKey::Named(NamedKey::F(number)) => Some(format!("F{number}")),
        BoundKey::Named(named) => {
            let (name, _) = NAMED.iter().find(|(_, known)| *known == named)?;
            Some(match *name {
                "pageup" => "PageUp".to_owned(),
                "pagedown" => "PageDown".to_owned(),
                name => capitalized(name),
            })
        }
        BoundKey::Char(' ') => Some("Space".to_owned()),
        BoundKey::Char(ch) => {
            // Only a capital that names the same key: that of `ß` is two letters.
            let upper: String = ch.to_uppercase().collect();
            Some(if single_char(&upper) == Some(ch) { upper } else { ch.to_string() })
        }
    }
}

fn capitalized(name: &str) -> String {
    let mut chars = name.chars();
    chars.next().into_iter().flat_map(char::to_uppercase).chain(chars).collect()
}

#[cfg(test)]
mod tests {
    use ferrum_config::Keybindings;

    use super::*;
    use crate::action::COMMANDS;

    #[test]
    fn every_default_is_captured_as_itself() {
        for (platform, chord) in COMMANDS
            .iter()
            .flat_map(|info| [(Platform::Other, info.chord), (Platform::Mac, info.chord_mac)])
        {
            let Some(chord) = Chord::parse(chord) else { continue };
            let Captured::Chord(captured) = capture(&press_of(&chord).unwrap()) else {
                panic!("{chord} is not captured")
            };
            assert_eq!(text(&captured, platform), text(&chord, platform));
            let keymap = Keymap::new(platform, &Keybindings::default());
            assert_eq!(keymap.owner_of(&captured), keymap.owner_of(&chord));
            assert!(keymap.owner_of(&chord).is_some(), "{chord}");
        }
    }

    /// `docs/09` §7 "All are rebindable", on every layout: the keys that were captured run it.
    #[test]
    fn every_letter_that_is_captured_is_found_again() {
        let action = ferrum_config::ActionName::try_from("zoom_pane".to_owned()).unwrap();
        let mods = Modifiers::CTRL.with(Modifiers::ALT);
        let step = if cfg!(miri) { 2_999 } else { 1 }; // all of them take Miri hours
        for ch in ('\u{21}'..='\u{ffff}').step_by(step).filter(|ch| ch.is_alphanumeric()) {
            let event = KeyEvent::press(Key::Char(ch), mods);
            let Captured::Chord(chord) = capture(&event) else { panic!("{ch} is not captured") };
            let mut user = Keybindings::default();
            user.bindings = vec![ferrum_config::Binding::new(action.clone(), Some(chord))];
            let keymap = Keymap::new(Platform::Other, &user);
            assert_eq!(keymap.lookup(&event), Some(Command::ZoomPane), "{ch}");
        }
    }

    #[test]
    fn keys_that_type_need_a_modifier() {
        let press = |key, mods| capture(&KeyEvent::press(key, mods));
        let shift = Modifiers::SHIFT;
        for (key, mods) in [
            (Key::Char('a'), Modifiers::NONE),
            (Key::Char('a'), shift),
            (Key::Named(NamedKey::Enter), shift),
            (Key::Named(NamedKey::Up), Modifiers::NONE),
        ] {
            assert_eq!(press(key, mods), Captured::NeedsModifier, "{key:?}");
        }
        assert_eq!(press(Key::Named(NamedKey::Shift), shift), Captured::Waiting);
        for (key, mods, name) in [
            (Key::Named(NamedKey::F(5)), Modifiers::NONE, "F5"),
            (Key::Named(NamedKey::PageUp), shift, "Shift+PageUp"),
            (Key::Char('+'), Modifiers::CTRL, "Ctrl++"),
            (Key::Char(' '), Modifiers::ALT, "Alt+Space"),
            (Key::Char('é'), Modifiers::SUPER, "Super+É"),
        ] {
            let Captured::Chord(chord) = press(key, mods) else { panic!("{name}") };
            assert_eq!(text(&chord, Platform::Other), name);
        }
    }

    #[test]
    fn macos_shows_signs_and_the_others_words() {
        for (chord, mac, other) in [
            ("Cmd+Shift+Opt+Ctrl+Enter", "⌃⌥⇧⌘↩", "Ctrl+Alt+Shift+Super+Enter"),
            ("Cmd+Opt+Left", "⌥⌘←", "Alt+Super+Left"),
            ("Cmd+Right", "⌘→", "Super+Right"),
            ("Cmd+Up", "⌘↑", "Super+Up"),
            ("Cmd+Down", "⌘↓", "Super+Down"),
            ("Ctrl+Shift+Tab", "⌃⇧⇥", "Ctrl+Shift+Tab"),
            ("Cmd+Escape", "⌘⎋", "Super+Esc"),
            ("Shift+PageUp", "⇧⇞", "Shift+PageUp"),
            ("Shift+PageDown", "⇧⇟", "Shift+PageDown"),
            ("Cmd+Home", "⌘↖", "Super+Home"),
            ("Cmd+End", "⌘↘", "Super+End"),
            ("Cmd+t", "⌘T", "Super+T"),
            ("Cmd+plus", "⌘+", "Super++"),
            ("F2", "F2", "F2"),
        ] {
            let chord = Chord::parse(chord).unwrap();
            assert_eq!(text(&chord, Platform::Mac), mac);
            assert_eq!(text(&chord, Platform::Other), other);
        }
        let keymap = Keymap::new(Platform::Mac, &Keybindings::default());
        let of = |command| keymap.text_of(command, Platform::Mac);
        assert_eq!(of(Command::ZoomPane).as_deref(), Some("⇧⌘↩"));
        let words = keymap.words_of(Command::ZoomPane, Platform::Mac);
        assert_eq!(words.as_deref(), Some("Shift+Cmd+Enter"));
    }
}
