//! `winit` keyboard events into `ferrum-ui` key events (`FR-TERM-008`): the key without
//! modifiers (kitty key codes), the typed text, the modifiers, the US-layout key at the same
//! position (kitty's base layout key), and the per-OS modifier rules `docs/11` lists:
//! macOS Option-as-Alt (§3), with the shortcuts naming Option still matching (`docs/09` §7), and
//! Windows `AltGr` (§4).

use ferrum_config::OptionAsAlt;
use ferrum_ui::Keymap;
use ferrum_ui::input::{Key, KeyEvent, KeyLocation, KeyState, MediaKey, Modifiers, NamedKey};
use winit::event::{ElementState, KeyEvent as WinitKey, Modifiers as WinitModifiers};
use winit::keyboard::{
    Key as WinitLogical, KeyCode, KeyLocation as WinitLocation, ModifiersKeyState, ModifiersState,
    NamedKey as N, PhysicalKey,
};
use winit::platform::modifier_supplement::KeyEventExtModifierSupplement as _;

mod held;

use held::{Locks, with_own};

/// Which Option key is held (macOS).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum OptionSide {
    Left,
    Right,
}

/// A system with a rule of its own for the modifiers of a key.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum System {
    Windows,
    Other,
}

const SYSTEM: System = if cfg!(windows) { System::Windows } else { System::Other };

/// The modifiers of `state`.
pub(crate) fn modifiers(state: ModifiersState) -> Modifiers {
    [
        (state.shift_key(), Modifiers::SHIFT),
        (state.alt_key(), Modifiers::ALT),
        (state.control_key(), Modifiers::CTRL),
        (state.super_key(), Modifiers::SUPER),
    ]
    .into_iter()
    .filter(|(held, _)| *held)
    .fold(Modifiers::NONE, |mods, (_, modifier)| mods.with(modifier))
}

/// What converting keys keeps between events.
#[derive(Debug, Default)]
pub(crate) struct KeyText {
    /// Text a converted event borrows.
    text: Option<String>,
    locks: Locks,
}

/// Converts `event` with the modifiers `held` and the `terminal.option_as_alt` setting; `None`
/// for keys Ferrum does not know (dead keys alone, browser keys). `shortcuts` is the window's
/// keymap: with Option composing (macOS), a key that is a shortcut with Option keeps it.
pub(crate) fn convert<'a>(
    event: &'a WinitKey,
    (held, option_as_alt): (WinitModifiers, OptionAsAlt),
    shortcuts: &Keymap,
    buffer: &'a mut KeyText,
) -> Option<KeyEvent<'a>> {
    let unmodified = event.key_without_modifiers();
    let key = key_of(&unmodified)?;
    let base = base_key(event.physical_key).filter(|base| Key::Char(*base) != key);
    let (state, location) = (state_of(event), location_of(event.location));
    let modifiers = modifiers(held.state());
    let (text, locks) = (event.text.as_deref(), Modifiers::NONE);
    let mut out = KeyEvent { key, modifiers, locks, state, location, text, base };
    out.locks = buffer.locks.after(&out);
    if cfg!(target_os = "macos") && modifiers.contains(Modifiers::ALT) {
        if option_is_alt(held, option_as_alt) {
            // Option acts as Alt: the key's own character, ESC-prefixed by the encoder.
            buffer.text = match &unmodified {
                WinitLogical::Character(ch) if modifiers.contains(Modifiers::SHIFT) => {
                    Some(ch.to_uppercase())
                }
                WinitLogical::Character(ch) => Some(ch.to_string()),
                _ => None,
            };
            out.text = buffer.text.as_deref();
        } else {
            out.modifiers = composing(&out, shortcuts);
        }
    }
    out.modifiers = settled(out, held, SYSTEM);
    Some(out)
}

/// The modifiers of `event` as `system` means them, its own key included.
fn settled(mut event: KeyEvent<'_>, held: WinitModifiers, system: System) -> Modifiers {
    if system == System::Windows {
        event.modifiers = without_altgr(&event);
    }
    with_own(&event, held)
}

/// The modifiers of `event` on Windows, where `AltGr` arrives as Ctrl+Alt with the character it
/// typed (`docs/11` §4): with one, they are not held; without, they are Ctrl and Alt.
fn without_altgr(event: &KeyEvent<'_>) -> Modifiers {
    let altgr = Modifiers::CTRL.with(Modifiers::ALT);
    if event.modifiers.contains(altgr) && printable(event.text) {
        event.modifiers.without(altgr)
    } else {
        event.modifiers
    }
}

/// The modifiers of `event`, pressed with an Option key that composes characters (macOS,
/// `option_as_alt` not covering it): a shortcut with Option (`Cmd+Opt+Up`, `docs/09` §7) keeps
/// it so the keymap matches; any other key types its composed text (`ñ`, `@`) without Alt.
fn composing(event: &KeyEvent<'_>, shortcuts: &Keymap) -> Modifiers {
    if shortcuts.lookup(event).is_some() {
        event.modifiers
    } else {
        event.modifiers.without(Modifiers::ALT)
    }
}

/// Whether the held Option key acts as Alt (macOS, `docs/11` §3).
fn option_is_alt(held: WinitModifiers, setting: OptionAsAlt) -> bool {
    let side = if held.lalt_state() == ModifiersKeyState::Pressed {
        OptionSide::Left
    } else {
        OptionSide::Right
    };
    matches!(
        (setting, side),
        (OptionAsAlt::Both, _)
            | (OptionAsAlt::Left, OptionSide::Left)
            | (OptionAsAlt::Right, OptionSide::Right)
    )
}

fn state_of(event: &WinitKey) -> KeyState {
    match (event.state, event.repeat) {
        (ElementState::Released, _) => KeyState::Released,
        (ElementState::Pressed, true) => KeyState::Repeated,
        (ElementState::Pressed, false) => KeyState::Pressed,
    }
}

fn location_of(location: WinitLocation) -> KeyLocation {
    match location {
        WinitLocation::Left => KeyLocation::Left,
        WinitLocation::Right => KeyLocation::Right,
        WinitLocation::Numpad => KeyLocation::Numpad,
        WinitLocation::Standard => KeyLocation::Standard,
    }
}

fn printable(text: Option<&str>) -> bool {
    text.is_some_and(|text| !text.is_empty() && !text.chars().any(char::is_control))
}

fn key_of(key: &WinitLogical) -> Option<Key> {
    match key {
        WinitLogical::Character(text) => {
            let ch = text.chars().next()?;
            Some(Key::Char(ch.to_lowercase().next().unwrap_or(ch)))
        }
        WinitLogical::Named(named) => named_key(*named),
        _ => None,
    }
}

fn named_key(key: N) -> Option<Key> {
    let named = match key {
        N::Space => return Some(Key::Char(' ')),
        N::Enter => NamedKey::Enter,
        N::Tab => NamedKey::Tab,
        N::Backspace => NamedKey::Backspace,
        N::Escape => NamedKey::Escape,
        N::Insert => NamedKey::Insert,
        N::Delete => NamedKey::Delete,
        N::Home => NamedKey::Home,
        N::End => NamedKey::End,
        N::PageUp => NamedKey::PageUp,
        N::PageDown => NamedKey::PageDown,
        N::ArrowUp => NamedKey::Up,
        N::ArrowDown => NamedKey::Down,
        N::ArrowLeft => NamedKey::Left,
        N::ArrowRight => NamedKey::Right,
        N::Clear => NamedKey::Begin,
        N::CapsLock => NamedKey::CapsLock,
        N::ScrollLock => NamedKey::ScrollLock,
        N::NumLock => NamedKey::NumLock,
        N::PrintScreen => NamedKey::PrintScreen,
        N::Pause => NamedKey::Pause,
        N::ContextMenu => NamedKey::Menu,
        N::Shift => NamedKey::Shift,
        N::Control => NamedKey::Control,
        N::Alt => NamedKey::Alt,
        N::Super => NamedKey::Super,
        N::Hyper => NamedKey::Hyper,
        N::Meta => NamedKey::Meta,
        N::AltGraph => NamedKey::AltGraph,
        other => media_key(other)
            .map(NamedKey::Media)
            .or_else(|| function_number(other).map(NamedKey::F))?,
    };
    Some(Key::Named(named))
}

fn media_key(key: N) -> Option<MediaKey> {
    Some(match key {
        N::MediaPlay => MediaKey::Play,
        N::MediaPause => MediaKey::Pause,
        N::MediaPlayPause => MediaKey::PlayPause,
        N::MediaStop => MediaKey::Stop,
        N::MediaFastForward => MediaKey::FastForward,
        N::MediaRewind => MediaKey::Rewind,
        N::MediaTrackNext => MediaKey::TrackNext,
        N::MediaTrackPrevious => MediaKey::TrackPrevious,
        N::MediaRecord => MediaKey::Record,
        N::AudioVolumeDown => MediaKey::LowerVolume,
        N::AudioVolumeUp => MediaKey::RaiseVolume,
        N::AudioVolumeMute => MediaKey::MuteVolume,
        _ => return None,
    })
}

/// The number of a function key F1–F35.
fn function_number(key: N) -> Option<u8> {
    const KEYS: [N; 35] = [
        N::F1,
        N::F2,
        N::F3,
        N::F4,
        N::F5,
        N::F6,
        N::F7,
        N::F8,
        N::F9,
        N::F10,
        N::F11,
        N::F12,
        N::F13,
        N::F14,
        N::F15,
        N::F16,
        N::F17,
        N::F18,
        N::F19,
        N::F20,
        N::F21,
        N::F22,
        N::F23,
        N::F24,
        N::F25,
        N::F26,
        N::F27,
        N::F28,
        N::F29,
        N::F30,
        N::F31,
        N::F32,
        N::F33,
        N::F34,
        N::F35,
    ];
    let index = KEYS.iter().position(|candidate| *candidate == key)?;
    u8::try_from(index + 1).ok()
}

/// The letter keys in order, for [`base_key`].
const LETTERS: [KeyCode; 26] = [
    KeyCode::KeyA,
    KeyCode::KeyB,
    KeyCode::KeyC,
    KeyCode::KeyD,
    KeyCode::KeyE,
    KeyCode::KeyF,
    KeyCode::KeyG,
    KeyCode::KeyH,
    KeyCode::KeyI,
    KeyCode::KeyJ,
    KeyCode::KeyK,
    KeyCode::KeyL,
    KeyCode::KeyM,
    KeyCode::KeyN,
    KeyCode::KeyO,
    KeyCode::KeyP,
    KeyCode::KeyQ,
    KeyCode::KeyR,
    KeyCode::KeyS,
    KeyCode::KeyT,
    KeyCode::KeyU,
    KeyCode::KeyV,
    KeyCode::KeyW,
    KeyCode::KeyX,
    KeyCode::KeyY,
    KeyCode::KeyZ,
];
/// The digit keys in order, for [`base_key`].
const DIGITS: [KeyCode; 10] = [
    KeyCode::Digit0,
    KeyCode::Digit1,
    KeyCode::Digit2,
    KeyCode::Digit3,
    KeyCode::Digit4,
    KeyCode::Digit5,
    KeyCode::Digit6,
    KeyCode::Digit7,
    KeyCode::Digit8,
    KeyCode::Digit9,
];

/// The US-layout character of the key at `physical` (kitty's base layout key).
fn base_key(physical: PhysicalKey) -> Option<char> {
    let PhysicalKey::Code(code) = physical else { return None };
    if let Some(index) = LETTERS.iter().position(|key| *key == code) {
        return char::from_u32(u32::from('a') + u32::try_from(index).ok()?);
    }
    if let Some(index) = DIGITS.iter().position(|key| *key == code) {
        return char::from_u32(u32::from('0') + u32::try_from(index).ok()?);
    }
    let symbol = match code {
        KeyCode::Minus => '-',
        KeyCode::Equal => '=',
        KeyCode::BracketLeft => '[',
        KeyCode::BracketRight => ']',
        KeyCode::Backslash => '\\',
        KeyCode::Semicolon => ';',
        KeyCode::Quote => '\'',
        KeyCode::Backquote => '`',
        KeyCode::Comma => ',',
        KeyCode::Period => '.',
        KeyCode::Slash => '/',
        _ => return None,
    };
    Some(symbol)
}

#[cfg(test)]
mod tests {
    use ferrum_config::Keybindings;
    use ferrum_ui::layout::Platform;

    use super::*;

    /// `docs/11` §4: `AltGr` types `@`, `{` and the like on many layouts, and Ctrl+Alt stays a
    /// chord where it types nothing.
    #[test]
    fn altgr_types_its_character_and_ctrl_alt_stays_a_chord() {
        let altgr = Modifiers::CTRL.with(Modifiers::ALT);
        for text in ["@", "{", "\u{20ac}"] {
            assert_eq!(without_altgr(&KeyEvent::typed(text, altgr)), Modifiers::NONE, "{text}");
        }
        let shifted = altgr.with(Modifiers::SHIFT);
        assert_eq!(without_altgr(&KeyEvent::typed("\u{1e9e}", shifted)), Modifiers::SHIFT);
        for event in [
            KeyEvent::press(Key::Named(NamedKey::Down), altgr),
            KeyEvent::press(Key::Char('q'), altgr),
            KeyEvent::typed("\u{11}", altgr),
        ] {
            assert_eq!(without_altgr(&event), altgr, "{event:?}");
        }
        assert_eq!(without_altgr(&KeyEvent::typed("a", Modifiers::ALT)), Modifiers::ALT);

        // Only Windows reports it so.
        let held = WinitModifiers::from(ModifiersState::CONTROL | ModifiersState::ALT);
        let at = KeyEvent::typed("@", altgr);
        assert_eq!(settled(at, held, System::Windows), Modifiers::NONE);
        assert_eq!(settled(at, held, System::Other), altgr);
        assert_eq!(SYSTEM == System::Windows, cfg!(windows));
    }

    #[test]
    fn option_composes_text_but_mac_shortcuts_with_option_still_match() {
        let keymap = Keymap::new(Platform::Mac, &Keybindings::default());
        let cmd_opt = Modifiers::SUPER.with(Modifiers::ALT);
        for named in
            [NamedKey::Up, NamedKey::Down, NamedKey::Left, NamedKey::Right, NamedKey::Escape]
        {
            let chord = KeyEvent::press(Key::Named(named), cmd_opt);
            assert_eq!(composing(&chord, &keymap), cmd_opt, "{named:?}: the shortcut keeps Option");
            assert!(
                keymap
                    .lookup(&KeyEvent { modifiers: composing(&chord, &keymap), ..chord })
                    .is_some()
            );
        }
        let n_tilde = KeyEvent::typed("ñ", Modifiers::ALT);
        assert_eq!(composing(&n_tilde, &keymap), Modifiers::NONE, "composed text, no Alt");
        let at = KeyEvent::typed("@", Modifiers::ALT.with(Modifiers::SHIFT));
        assert_eq!(composing(&at, &keymap), Modifiers::SHIFT);
    }
}
