//! Shortcuts to commands (`FR-UI-014`, `docs/09` §7): the default chords of [`COMMANDS`] for the
//! platform family, changed by the user's `keybindings.toml` entries, looked up for each key
//! press before the key goes to the terminal.

use std::collections::HashMap;

use ferrum_config::{Binding as UserBinding, Chord, Keybindings};

use crate::action::{COMMANDS, Command, CommandInfo};
use crate::input::{Key, KeyEvent, KeyState, MAX_F, Modifiers, NamedKey};
use crate::layout::Platform;

pub(crate) mod chord;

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

impl BoundKey {
    fn press(self, modifiers: Modifiers) -> KeyEvent<'static> {
        let key = match self {
            Self::Char(ch) => Key::Char(ch),
            Self::Named(named) => Key::Named(named),
        };
        KeyEvent::press(key, modifiers)
    }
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
        let mut chords: Vec<(Command, Option<Chord>)> =
            COMMANDS.iter().map(|info| (info.command, default_chord(info, platform))).collect();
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
            Key::Char(ch) => BoundKey::Char(fold(ch)),
            Key::Named(named) => BoundKey::Named(named),
        };
        let typed = event.printable_text().and_then(single_char).map(BoundKey::Char);
        let base = event.base.map(|ch| BoundKey::Char(fold(ch)));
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

    /// The key press that triggers `command`, if it has a chord.
    pub fn press_for(&self, command: Command) -> Option<KeyEvent<'static>> {
        let binding = self.bindings.iter().find(|binding| binding.command == command)?;
        Some(binding.key.press(binding.modifiers))
    }

    /// Whether `command` has a chord.
    pub fn is_bound(&self, command: Command) -> bool {
        self.bindings.iter().any(|binding| binding.command == command)
    }
}

/// The chord `docs/09` §7 gives `info` on `platform`.
pub(crate) fn default_chord(info: &CommandInfo, platform: Platform) -> Option<Chord> {
    Chord::parse(match platform {
        Platform::Mac => info.chord_mac,
        Platform::Other => info.chord,
    })
}

/// `wanted` without the shortcuts whose keys another action has, there or by default, and how
/// many those are. Their actions have their default instead, or nothing when that is taken too.
pub fn without_conflicts(platform: Platform, wanted: &Keybindings) -> (Keybindings, usize) {
    // The last entry of an action counts; one of a newer Ferrum stays as it is.
    let (mut last, mut result) = (Vec::<&UserBinding>::new(), Keybindings::default());
    for binding in &wanted.bindings {
        if COMMANDS.iter().any(|info| info.name == binding.action.as_str()) {
            last.retain(|known| known.action != binding.action);
            last.push(binding);
        } else {
            result.bindings.push(binding.clone());
        }
    }
    let mut others = Keybindings::default();
    others.bindings.extend(last.iter().map(|b| UserBinding::new(b.action.clone(), None)));
    let mut chords = Chords::new(platform, &others);
    let (kept, refused): (Vec<_>, Vec<_>) = last.into_iter().partition(|b| chords.claim(b));
    result.bindings.extend(kept.into_iter().cloned());
    for binding in &refused {
        let info = COMMANDS.iter().find(|info| info.name == binding.action.as_str());
        let default = info.and_then(|info| default_chord(info, platform));
        if !chords.claim(&UserBinding::new(binding.action.clone(), default)) {
            result.bindings.push(UserBinding::new(binding.action.clone(), None));
        }
    }
    (result, refused.len())
}

/// The chords in use, for bindings that join these (`docs/09` §8, conflict detection).
#[derive(Debug, Clone)]
pub struct Chords(HashMap<(BoundKey, Modifiers), String>);

impl Chords {
    /// The chords of the defaults of `platform` with the changes of `user`.
    pub fn new(platform: Platform, user: &Keybindings) -> Self {
        let action = |command| COMMANDS.iter().find(|info| info.command == command);
        let bindings = Keymap::new(platform, user).bindings.into_iter();
        let taken = bindings
            .filter_map(|b| Some(((b.key, b.modifiers), action(b.command)?.name.to_owned())));
        Self(taken.collect())
    }

    /// Takes the chord of `binding` for its action; `false` when another action has it. A
    /// binding without keys, or with a key no event can match, takes none.
    pub fn claim(&mut self, binding: &UserBinding) -> bool {
        let Some(chord) = &binding.keys else { return true };
        let Some(key) = bound_key(chord.key()) else { return true };
        let action = binding.action.as_str();
        self.0.entry((key, modifiers(chord))).or_insert_with(|| action.to_owned()).as_str()
            == action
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
    Some(bound_key(chord.key())?.press(modifiers(chord)))
}

/// The only character of `text`, if it is one character.
fn single_char(text: &str) -> Option<char> {
    let mut chars = text.chars();
    let ch = chars.next()?;
    chars.next().is_none().then_some(fold(ch))
}

/// The letter of a key whatever its case; a letter without a lower case of one character is
/// itself.
fn fold(ch: char) -> char {
    let mut lower = ch.to_lowercase();
    match (lower.next(), lower.next()) {
        (Some(lower), None) => lower,
        _ => ch,
    }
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
    single_char(name).map(BoundKey::Char)
}

#[cfg(test)]
mod tests;
