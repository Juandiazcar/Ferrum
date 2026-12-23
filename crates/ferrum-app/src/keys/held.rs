//! What is held or locked while a key event happens (kitty keyboard protocol, *Modifiers*), where
//! the windowing system does not say it.

use ferrum_ui::input::{Key, KeyEvent, KeyLocation, KeyState, Modifiers, NamedKey};
use winit::event::Modifiers as WinitModifiers;
use winit::keyboard::ModifiersKeyState;

/// Whether Caps Lock and Num Lock are on, read from the keys themselves: `winit` reports neither
/// on any system.
// shortcut: a lock turned on elsewhere is known at the first letter or keypad key after that;
// ask winit once it reports lock states.
#[derive(Debug, Default)]
pub(super) struct Locks(Modifiers);

impl Locks {
    /// The locks as of `event`, its own effect included.
    pub(super) fn after(&mut self, event: &KeyEvent<'_>) -> Modifiers {
        let is_press = event.state == KeyState::Pressed;
        match event.key {
            Key::Named(NamedKey::CapsLock) if is_press => self.toggle(Modifiers::CAPS_LOCK),
            Key::Named(NamedKey::NumLock) if is_press => self.toggle(Modifiers::NUM_LOCK),
            Key::Char('0'..='9') if event.location == KeyLocation::Numpad => {
                // A Mac's keypad has no Num Lock: it always types.
                if cfg!(not(target_os = "macos")) {
                    self.0 = self.0.with(Modifiers::NUM_LOCK);
                }
            }
            Key::Named(
                NamedKey::Insert
                | NamedKey::End
                | NamedKey::Down
                | NamedKey::PageDown
                | NamedKey::Left
                | NamedKey::Begin
                | NamedKey::Right
                | NamedKey::Home
                | NamedKey::Up
                | NamedKey::PageUp,
            ) if event.location == KeyLocation::Numpad => {
                self.0 = self.0.without(Modifiers::NUM_LOCK);
            }
            Key::Char(key) if event.modifiers.without(Modifiers::SHIFT).is_empty() => {
                let typed = event.text.and_then(|text| text.chars().next());
                if let Some(typed) = typed.filter(|_| key.to_uppercase().next() != Some(key)) {
                    let is_shifted = event.modifiers.contains(Modifiers::SHIFT);
                    self.0 = self.0.without(Modifiers::CAPS_LOCK);
                    if typed.is_uppercase() != is_shifted {
                        self.0 = self.0.with(Modifiers::CAPS_LOCK);
                    }
                }
            }
            _ => {}
        }
        self.0
    }

    fn toggle(&mut self, lock: Modifiers) {
        self.0 = if self.0.contains(lock) { self.0.without(lock) } else { self.0.with(lock) };
    }
}

/// `modifiers` with the effect of `event` when its key is a modifier: set by its press and gone
/// after its release (kitty keyboard protocol, *Modifiers*), whichever of the key and the change
/// of the modifiers the system reports first. A release keeps it while the `other` key is held.
pub(super) fn with_own(event: &KeyEvent<'_>, held: WinitModifiers) -> Modifiers {
    let Key::Named(key) = event.key else { return event.modifiers };
    let is_left = event.location != KeyLocation::Right;
    let (own, other) = match key {
        NamedKey::Shift if is_left => (Modifiers::SHIFT, held.rshift_state()),
        NamedKey::Shift => (Modifiers::SHIFT, held.lshift_state()),
        NamedKey::Control if is_left => (Modifiers::CTRL, held.rcontrol_state()),
        NamedKey::Control => (Modifiers::CTRL, held.lcontrol_state()),
        NamedKey::Alt if is_left => (Modifiers::ALT, held.ralt_state()),
        NamedKey::Alt => (Modifiers::ALT, held.lalt_state()),
        NamedKey::Super if is_left => (Modifiers::SUPER, held.rsuper_state()),
        NamedKey::Super => (Modifiers::SUPER, held.lsuper_state()),
        _ => return event.modifiers,
    };
    if event.state == KeyState::Released && other != ModifiersKeyState::Pressed {
        event.modifiers.without(own)
    } else {
        event.modifiers.with(own)
    }
}

#[cfg(test)]
mod tests {
    use winit::keyboard::ModifiersState;

    use super::*;

    #[test]
    fn locks_follow_their_keys_and_what_the_other_keys_type() {
        let mut locks = Locks::default();
        let key = |key| KeyEvent::press(Key::Named(key), Modifiers::NONE);
        assert_eq!(locks.after(&key(NamedKey::CapsLock)), Modifiers::CAPS_LOCK);
        let release = KeyEvent { state: KeyState::Released, ..key(NamedKey::CapsLock) };
        assert_eq!(locks.after(&release), Modifiers::CAPS_LOCK, "the press toggled it");
        assert_eq!(locks.after(&KeyEvent::typed("a", Modifiers::NONE)), Modifiers::NONE);
        assert_eq!(locks.after(&KeyEvent::typed("A", Modifiers::NONE)), Modifiers::CAPS_LOCK);
        assert_eq!(locks.after(&KeyEvent::typed("1", Modifiers::NONE)), Modifiers::CAPS_LOCK);
        assert_eq!(locks.after(&KeyEvent::typed("A", Modifiers::SHIFT)), Modifiers::NONE);
        let pad = |event| KeyEvent { location: KeyLocation::Numpad, ..event };
        let digit = locks.after(&pad(KeyEvent::typed("7", Modifiers::NONE)));
        assert_eq!(digit.contains(Modifiers::NUM_LOCK), cfg!(not(target_os = "macos")));
        assert_eq!(locks.after(&pad(key(NamedKey::Home))), Modifiers::NONE);
    }

    #[test]
    fn a_modifier_key_reports_its_own_effect() {
        let shift = KeyEvent::press(Key::Named(NamedKey::Shift), Modifiers::NONE);
        let held = |state: ModifiersState| WinitModifiers::from(state);
        assert_eq!(with_own(&shift, held(ModifiersState::empty())), Modifiers::SHIFT);
        let release = KeyEvent { state: KeyState::Released, modifiers: Modifiers::SHIFT, ..shift };
        assert_eq!(with_own(&release, held(ModifiersState::SHIFT)), Modifiers::NONE);
        let letter = KeyEvent::typed("a", Modifiers::CTRL);
        assert_eq!(with_own(&letter, held(ModifiersState::CONTROL)), Modifiers::CTRL);
    }
}
