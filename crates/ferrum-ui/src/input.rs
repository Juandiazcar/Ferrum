//! Input mapping: keys, mouse and focus into the bytes a terminal program expects, per the modes
//! the daemon reports (`docs/02` §4: "keystrokes already encoded by the UI per terminal modes
//! reported by D").
//!
//! - [`encode_key`]: the kitty keyboard protocol when the program pushed flags and the setting
//!   allows it (`FR-TERM-008`), the legacy xterm encoding otherwise.
//! - [`encode_mouse`] and [`encode_focus`]: mouse tracking and focus reports (`FR-TERM-005`).
//!
//! Encoders append to a caller buffer and never allocate once it has room.

mod key;
mod kitty;
mod legacy;
mod mouse;

pub use key::{Key, KeyEvent, KeyLocation, KeyState, MAX_F, MediaKey, Modifiers, NamedKey};
pub use kitty::{DISAMBIGUATE, REPORT_ALL, REPORT_ALTERNATES, REPORT_EVENTS, REPORT_TEXT};
pub use mouse::{Focus, MouseAction, MouseButton, MouseEvent, encode_focus, encode_mouse};

use ferrum_proto::{Modes, TerminalModes};

pub(crate) use mouse::tracking as mouse_tracking;

/// Escape.
const ESC: u8 = 0x1B;
/// Control Sequence Introducer (7-bit).
const CSI: &[u8] = b"\x1b[";
/// Single Shift 3 (7-bit).
const SS3: &[u8] = b"\x1bO";

/// The kitty keyboard protocol setting (`terminal.kitty_keyboard`, `FR-TERM-008`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum KittyKeyboard {
    /// Honor the flags programs push.
    Enabled,
    /// Always use the legacy encoding.
    Disabled,
}

/// Appends the bytes `event` sends to the program to `out` (nothing for events the program does
/// not see, such as releases without kitty event reporting).
pub fn encode_key(
    event: &KeyEvent<'_>,
    modes: TerminalModes,
    kitty: KittyKeyboard,
    out: &mut Vec<u8>,
) {
    let legacy = legacy::LegacyModes {
        app_cursor: modes.modes.contains(Modes::APP_CURSOR),
        app_keypad: modes.modes.contains(Modes::APP_KEYPAD),
        newline: modes.modes.contains(Modes::LINE_FEED_NEWLINE),
    };
    match kitty {
        KittyKeyboard::Enabled if modes.kitty_keyboard != 0 => {
            kitty::encode(event, modes.kitty_keyboard, legacy, out);
        }
        _ => legacy::encode(event, legacy, out),
    }
}

/// Appends `count` presses of the up or down arrow: the wheel on the alternate screen when the
/// program does not track the mouse (alternate scroll, mode 1007).
pub fn encode_alternate_scroll(
    direction: ScrollDirection,
    count: u16,
    modes: TerminalModes,
    out: &mut Vec<u8>,
) {
    let key = match direction {
        ScrollDirection::Up => NamedKey::Up,
        ScrollDirection::Down => NamedKey::Down,
    };
    let event = KeyEvent::press(Key::Named(key), Modifiers::NONE);
    for _ in 0..count {
        encode_key(&event, modes, KittyKeyboard::Disabled, out);
    }
}

/// Which way the wheel turned.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ScrollDirection {
    /// Toward older lines.
    Up,
    /// Toward newer lines.
    Down,
}

/// Appends the decimal digits of `value`.
fn write_number(out: &mut Vec<u8>, value: u32) {
    let mut digits = [0_u8; 10];
    let mut at = digits.len();
    let mut rest = value;
    loop {
        at -= 1;
        // INVARIANT: `rest % 10` is a digit and `at` stays in bounds: u32 has at most 10 digits.
        #[allow(clippy::indexing_slicing, clippy::cast_possible_truncation, reason = "see above")]
        {
            digits[at] = b'0' + (rest % 10) as u8;
        }
        rest /= 10;
        if rest == 0 {
            break;
        }
    }
    out.extend_from_slice(digits.get(at..).unwrap_or_default());
}

#[cfg(test)]
mod terminfo_tests;
#[cfg(test)]
mod tests;
