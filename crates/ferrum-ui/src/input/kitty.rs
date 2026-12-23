//! The kitty keyboard protocol (`FR-TERM-008`, progressive enhancement), for programs that push
//! flags with `CSI > flags u` (`ferrum-vt` tracks the stack; the daemon reports the active
//! flags in `TerminalModes::kitty_keyboard`).
//!
//! Spec: <https://sw.kovidgoyal.net/kitty/keyboard-protocol/>. A key is sent as
//! `CSI code[:shifted[:base]] [; modifiers[:event]] [; text] u`, or for the keys that keep a
//! legacy final byte as `CSI number [; modifiers[:event]] ~` / `CSI 1 ; modifiers X`.
//!
//! | Flag | Effect here |
//! |---|---|
//! | 1 disambiguate | Esc and keys with Ctrl/Alt become `CSI u`; keypad keys without text (Enter, arrows, Home, End, Page Up/Down, Insert, Delete, Begin) get their own `KP_*` codes; text keys and the main unmodified Enter, Tab, Backspace stay as text/legacy |
//! | 2 report events | repeats (`:2`) and releases (`:3`) of keys sent as escapes |
//! | 4 alternate keys | the shifted key and the base-layout key after the code |
//! | 8 all keys as escapes | every key, text keys and lone modifiers included, as `CSI u` |
//! | 16 associated text | the typed text as code points, with flag 8 |
//!
//! Caps Lock (64) and Num Lock (128) are reported with every key under flag 8, and otherwise only
//! with keys that type no text, so programs that ignore them keep working (spec, *Disambiguate
//! escape codes*). Hyper and Meta are sent as keys; no windowing system Ferrum uses tells whether
//! they are held during another key.

use super::key::{Key, KeyEvent, KeyLocation, KeyState, MAX_F, MediaKey, Modifiers, NamedKey};
use super::legacy::{self, LegacyModes, Sequence};
use super::{CSI, write_number};

/// Kitty flag: disambiguate escape codes.
pub const DISAMBIGUATE: u8 = 1;
/// Kitty flag: report event types.
pub const REPORT_EVENTS: u8 = 1 << 1;
/// Kitty flag: report alternate keys.
pub const REPORT_ALTERNATES: u8 = 1 << 2;
/// Kitty flag: report all keys as escape codes.
pub const REPORT_ALL: u8 = 1 << 3;
/// Kitty flag: report associated text.
pub const REPORT_TEXT: u8 = 1 << 4;

/// Kitty's private-use code of F13; F14..F35 follow.
const F13_CODE: u32 = 57_376;
/// Kitty's private-use code of keypad 0; the other keypad keys follow (`KP_0`..`KP_9`,
/// `KP_DECIMAL`, `KP_DIVIDE`, `KP_MULTIPLY`, `KP_SUBTRACT`, `KP_ADD`, `KP_ENTER`, `KP_EQUAL`).
const KP_0_CODE: u32 = 57_399;
/// Offsets from `KP_0` of the keypad's symbol keys.
const KP_DECIMAL_OFFSET: u32 = 10;
const KP_DIVIDE_OFFSET: u32 = 11;
const KP_MULTIPLY_OFFSET: u32 = 12;
const KP_SUBTRACT_OFFSET: u32 = 13;
const KP_ADD_OFFSET: u32 = 14;
const KP_EQUAL_OFFSET: u32 = 16;
/// Kitty's code of the keypad's Enter.
const KP_ENTER_CODE: u32 = 57_414;
/// Kitty's codes of the keypad's keys without text (Num Lock off): `KP_LEFT` .. `KP_BEGIN`.
const KP_LEFT_CODE: u32 = 57_417;
const KP_RIGHT_CODE: u32 = 57_418;
const KP_UP_CODE: u32 = 57_419;
const KP_DOWN_CODE: u32 = 57_420;
const KP_PAGE_UP_CODE: u32 = 57_421;
const KP_PAGE_DOWN_CODE: u32 = 57_422;
const KP_HOME_CODE: u32 = 57_423;
const KP_END_CODE: u32 = 57_424;
const KP_INSERT_CODE: u32 = 57_425;
const KP_DELETE_CODE: u32 = 57_426;
const KP_BEGIN_CODE: u32 = 57_427;
/// The C0 and DEL codes kitty keeps for Enter, Tab, Backspace and Escape.
const ENTER_CODE: u32 = 0x0D;
const TAB_CODE: u32 = 0x09;
const BACKSPACE_CODE: u32 = 0x7F;
const ESCAPE_CODE: u32 = 0x1B;
/// F3 is `CSI 13 ~` under the protocol (`CSI R` is the cursor position report).
const F3_TILDE: u32 = 13;
/// The first function key past the twelve with legacy codes.
const FIRST_PRIVATE_F: u8 = 13;
/// The legacy final-form number before a modifier parameter (`CSI 1 ; m X`).
const DEFAULT_NUMBER: u32 = 1;
/// Event types of flag 2: repeat and release (press is the default, 1).
const EVENT_REPEAT: u32 = 2;
const EVENT_RELEASE: u32 = 3;
/// Kitty's codes of the lock and system keys.
const CAPS_LOCK_CODE: u32 = 57_358;
const SCROLL_LOCK_CODE: u32 = 57_359;
const NUM_LOCK_CODE: u32 = 57_360;
const PRINT_SCREEN_CODE: u32 = 57_361;
const PAUSE_CODE: u32 = 57_362;
const MENU_CODE: u32 = 57_363;
/// Kitty's codes of the modifier keys: left Shift, Ctrl, Alt, Super, then the right ones.
const LEFT_SHIFT_CODE: u32 = 57_441;
const LEFT_CONTROL_CODE: u32 = 57_442;
const LEFT_ALT_CODE: u32 = 57_443;
const LEFT_SUPER_CODE: u32 = 57_444;
const LEFT_HYPER_CODE: u32 = 57_445;
const LEFT_META_CODE: u32 = 57_446;
const RIGHT_SHIFT_CODE: u32 = 57_447;
/// Kitty's code of the ISO level 3 shift (`AltGr`).
const ISO_LEVEL3_SHIFT_CODE: u32 = 57_453;
/// Kitty's code of the first media key ([`MediaKey::Play`]); the others follow in order.
const MEDIA_PLAY_CODE: u32 = 57_428;

/// Appends the encoding of `event` under the kitty `flags` (non-zero) to `out`.
pub(crate) fn encode(event: &KeyEvent<'_>, flags: u8, modes: LegacyModes, out: &mut Vec<u8>) {
    let all = flags & REPORT_ALL != 0;
    let events = flags & REPORT_EVENTS != 0;
    if event.state == KeyState::Released && !events {
        return;
    }
    if !all && is_plain_text(event) {
        if event.state != KeyState::Released {
            // Keypad keys that type text send the text under the protocol, not `SS3`.
            legacy::encode(event, LegacyModes { app_keypad: false, ..modes }, out);
        }
        return;
    }
    if !all && is_legacy_control(event) {
        if event.state != KeyState::Released {
            legacy::encode(event, modes, out);
        }
        return;
    }
    let Some(code) = key_code(event) else { return };
    if !all && matches!(event.key, Key::Named(key) if key.is_modifier()) {
        return;
    }
    write(event, code, flags, out);
}

/// A key that types text with at most Shift held: sent as its text unless flag 8 is set.
fn is_plain_text(event: &KeyEvent<'_>) -> bool {
    matches!(event.key, Key::Char(_))
        && event.modifiers.without(Modifiers::SHIFT).is_empty()
        && event.printable_text().is_some()
}

/// Enter, Tab and Backspace without modifiers keep their legacy bytes unless flag 8 is set (spec:
/// so `reset` can be typed after a crashed program).
fn is_legacy_control(event: &KeyEvent<'_>) -> bool {
    let control =
        matches!(event.key, Key::Named(NamedKey::Enter | NamedKey::Tab | NamedKey::Backspace));
    control && event.modifiers.is_empty() && event.location != KeyLocation::Numpad
}

/// The key number and final byte.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Code {
    number: u32,
    final_byte: u8,
}

impl Code {
    const fn u(number: u32) -> Self {
        Self { number, final_byte: b'u' }
    }
}

fn key_code(event: &KeyEvent<'_>) -> Option<Code> {
    match event.key {
        Key::Char(ch) if event.location == KeyLocation::Numpad => {
            Some(Code::u(keypad_code(ch).unwrap_or(u32::from(ch))))
        }
        Key::Char(ch) => Some(Code::u(u32::from(ch))),
        Key::Named(named) => named_code(named, event.location),
    }
}

/// The kitty number of a keypad key.
fn keypad_code(ch: char) -> Option<u32> {
    let offset = match ch {
        '0'..='9' => u32::from(ch) - u32::from('0'),
        '.' | ',' => KP_DECIMAL_OFFSET,
        '/' => KP_DIVIDE_OFFSET,
        '*' => KP_MULTIPLY_OFFSET,
        '-' => KP_SUBTRACT_OFFSET,
        '+' => KP_ADD_OFFSET,
        '=' => KP_EQUAL_OFFSET,
        _ => return None,
    };
    Some(KP_0_CODE + offset)
}

fn named_code(key: NamedKey, location: KeyLocation) -> Option<Code> {
    if location == KeyLocation::Numpad
        && let Some(code) = keypad_named_code(key)
    {
        return Some(Code::u(code));
    }
    let right = location == KeyLocation::Right;
    let side = |left: u32| if right { left + (RIGHT_SHIFT_CODE - LEFT_SHIFT_CODE) } else { left };
    let code = match key {
        NamedKey::Enter => Code::u(ENTER_CODE),
        NamedKey::Tab => Code::u(TAB_CODE),
        NamedKey::Backspace => Code::u(BACKSPACE_CODE),
        NamedKey::Escape => Code::u(ESCAPE_CODE),
        NamedKey::F(3) => Code { number: F3_TILDE, final_byte: b'~' },
        NamedKey::F(n @ FIRST_PRIVATE_F..=MAX_F) => {
            Code::u(F13_CODE + u32::from(n - FIRST_PRIVATE_F))
        }
        NamedKey::CapsLock => Code::u(CAPS_LOCK_CODE),
        NamedKey::ScrollLock => Code::u(SCROLL_LOCK_CODE),
        NamedKey::NumLock => Code::u(NUM_LOCK_CODE),
        NamedKey::PrintScreen => Code::u(PRINT_SCREEN_CODE),
        NamedKey::Pause => Code::u(PAUSE_CODE),
        NamedKey::Menu => Code::u(MENU_CODE),
        NamedKey::Shift => Code::u(side(LEFT_SHIFT_CODE)),
        NamedKey::Control => Code::u(side(LEFT_CONTROL_CODE)),
        NamedKey::Alt => Code::u(side(LEFT_ALT_CODE)),
        NamedKey::Super => Code::u(side(LEFT_SUPER_CODE)),
        NamedKey::Hyper => Code::u(side(LEFT_HYPER_CODE)),
        NamedKey::Meta => Code::u(side(LEFT_META_CODE)),
        NamedKey::AltGraph => Code::u(ISO_LEVEL3_SHIFT_CODE),
        NamedKey::Media(media) => Code::u(MEDIA_PLAY_CODE + media_offset(media)),
        _ => match legacy::function_sequence(key)? {
            Sequence::Cursor(byte) | Sequence::Ss3(byte) | Sequence::Csi(byte) => {
                Code { number: DEFAULT_NUMBER, final_byte: byte }
            }
            Sequence::Tilde(number) => Code { number: u32::from(number), final_byte: b'~' },
        },
    };
    Some(code)
}

/// The offset of a media key from [`MEDIA_PLAY_CODE`].
fn media_offset(key: MediaKey) -> u32 {
    match key {
        MediaKey::Play => 0,
        MediaKey::Pause => 1,
        MediaKey::PlayPause => 2,
        MediaKey::Reverse => 3,
        MediaKey::Stop => 4,
        MediaKey::FastForward => 5,
        MediaKey::Rewind => 6,
        MediaKey::TrackNext => 7,
        MediaKey::TrackPrevious => 8,
        MediaKey::Record => 9,
        MediaKey::LowerVolume => 10,
        MediaKey::RaiseVolume => 11,
        MediaKey::MuteVolume => 12,
    }
}

/// The modifiers sent with `event`: the held ones, and the locks that are on unless the key types
/// text (Enter, Tab and Backspace count: their bytes are text) and flag 8 is not set.
fn sent_modifiers(event: &KeyEvent<'_>, flags: u8) -> Modifiers {
    let types_text = matches!(
        event.key,
        Key::Char(_) | Key::Named(NamedKey::Enter | NamedKey::Tab | NamedKey::Backspace)
    );
    if types_text && flags & REPORT_ALL == 0 {
        event.modifiers
    } else {
        event.modifiers.with(event.locks)
    }
}

/// The kitty code of a keypad key that types no text (kitty spec, flag 1: "all non text keypad
/// keys will be reported as separate keys").
fn keypad_named_code(key: NamedKey) -> Option<u32> {
    Some(match key {
        NamedKey::Enter => KP_ENTER_CODE,
        NamedKey::Left => KP_LEFT_CODE,
        NamedKey::Right => KP_RIGHT_CODE,
        NamedKey::Up => KP_UP_CODE,
        NamedKey::Down => KP_DOWN_CODE,
        NamedKey::PageUp => KP_PAGE_UP_CODE,
        NamedKey::PageDown => KP_PAGE_DOWN_CODE,
        NamedKey::Home => KP_HOME_CODE,
        NamedKey::End => KP_END_CODE,
        NamedKey::Insert => KP_INSERT_CODE,
        NamedKey::Delete => KP_DELETE_CODE,
        NamedKey::Begin => KP_BEGIN_CODE,
        _ => return None,
    })
}

/// Writes `CSI code[:alternates] [; mods[:event]] [; text] final`.
fn write(event: &KeyEvent<'_>, code: Code, flags: u8, out: &mut Vec<u8>) {
    let mods = sent_modifiers(event, flags);
    let event_type = match event.state {
        KeyState::Pressed => None,
        _ if flags & REPORT_EVENTS == 0 => None,
        KeyState::Repeated => Some(EVENT_REPEAT),
        KeyState::Released => Some(EVENT_RELEASE),
    };
    let text = (flags & REPORT_ALL != 0 && flags & REPORT_TEXT != 0)
        .then(|| event.printable_text())
        .flatten()
        .filter(|_| event.state != KeyState::Released);
    out.extend_from_slice(CSI);
    let omit_number =
        code.final_byte != b'u' && code.final_byte != b'~' && code.number == DEFAULT_NUMBER;
    let has_params = !mods.is_empty() || event_type.is_some() || text.is_some();
    if !omit_number || has_params {
        write_number(out, code.number);
    }
    if code.final_byte == b'u' && flags & REPORT_ALTERNATES != 0 {
        write_alternates(event, code.number, out);
    }
    if has_params {
        out.push(b';');
        write_number(out, mods.param());
        if let Some(event_type) = event_type {
            out.push(b':');
            write_number(out, event_type);
        }
    }
    if let Some(text) = text {
        write_text(text, out);
    }
    out.push(code.final_byte);
}

/// `;` and the code points of `text`.
fn write_text(text: &str, out: &mut Vec<u8>) {
    let mut separator = b';';
    for ch in text.chars() {
        out.push(std::mem::replace(&mut separator, b':'));
        write_number(out, u32::from(ch));
    }
}

/// `:shifted` when Shift changes the key, `::base`/`:shifted:base` when the base layout key
/// differs.
fn write_alternates(event: &KeyEvent<'_>, number: u32, out: &mut Vec<u8>) {
    let shifted = event
        .modifiers
        .contains(Modifiers::SHIFT)
        .then(|| event.printable_text().and_then(|text| text.chars().next()))
        .flatten()
        .map(u32::from)
        .filter(|&shifted| shifted != number);
    let base = event.base.map(u32::from).filter(|&base| base != number);
    if shifted.is_none() && base.is_none() {
        return;
    }
    out.push(b':');
    if let Some(shifted) = shifted {
        write_number(out, shifted);
    }
    if let Some(base) = base {
        out.push(b':');
        write_number(out, base);
    }
}
