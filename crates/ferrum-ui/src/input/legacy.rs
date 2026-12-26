//! The legacy (xterm) key encoding (`FR-TERM-008`), used when the program has not asked for the
//! kitty keyboard protocol.
//!
//! - Text keys send their text; Ctrl turns `@`, letters and `[\]^_` (and the digit row and `?`,
//!   as xterm) into C0 controls; Alt prefixes ESC (xterm `metaSendsEscape`).
//! - Cursor, Home and End keys send `CSI X`, or `SS3 X` in application cursor mode (DECCKM); with
//!   modifiers `CSI 1 ; m X`, where `m` is one plus the modifier bits (xterm
//!   `modifyCursorKeys`).
//! - Editing keys and F5–F20 send `CSI n ~` (`CSI n ; m ~`), F1–F4 `SS3 P`..`SS3 S`
//!   (`CSI 1 ; m P`..).
//! - The keypad sends `SS3` sequences in application keypad mode (DECKPAM).
//!
//! xterm ctlseqs: "PC-Style Function Keys", "VT220-Style Function Keys", "Alt and Meta Keys".

use super::key::{Key, KeyEvent, KeyLocation, KeyState, Modifiers, NamedKey};
use super::{CSI, ESC, SS3, write_number};

/// The C0 controls Ctrl sends with a character (xterm): NUL, then Ctrl+A (SOH) onward, and FS,
/// GS, RS and US (ESC and DEL are shared with the other keys).
const NUL: u8 = 0x00;
const CTRL_A: u8 = 0x01;
const FS: u8 = 0x1C;
const GS: u8 = 0x1D;
const RS: u8 = 0x1E;
const US: u8 = 0x1F;

/// Whether the cursor keys and keypad use their application sequences.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) struct LegacyModes {
    /// DECCKM.
    pub(crate) app_cursor: bool,
    /// DECKPAM.
    pub(crate) app_keypad: bool,
    /// LNM: Enter sends CR LF.
    pub(crate) newline: bool,
}

/// Appends the legacy encoding of `event` to `out`; nothing for releases and lone modifiers.
pub(crate) fn encode(event: &KeyEvent<'_>, modes: LegacyModes, out: &mut Vec<u8>) {
    if event.state == KeyState::Released {
        return;
    }
    let held = event.modifiers;
    match event.key {
        Key::Named(named) => named_key(event, named, modes, out),
        Key::Char(ch) => {
            let keypad = event.location == KeyLocation::Numpad && modes.app_keypad;
            if keypad
                && held.is_empty()
                && let Some(code) = keypad_final(ch)
            {
                out.extend_from_slice(SS3);
                out.push(code);
                return;
            }
            char_key(ch, event, out);
        }
    }
}

/// A text key: control code with Ctrl, ESC prefix with Alt.
fn char_key(ch: char, event: &KeyEvent<'_>, out: &mut Vec<u8>) {
    let mods = event.modifiers;
    if mods.contains(Modifiers::SUPER) {
        return; // a shortcut (Cmd on macOS) that ran nothing: it has no encoding and is not typed
    }
    let alt = mods.contains(Modifiers::ALT);
    if mods.contains(Modifiers::CTRL) {
        let typed = event.printable_text().and_then(|text| text.chars().next()).unwrap_or(ch);
        if let Some(code) = control_code(typed).or_else(|| control_code(ch)) {
            if alt {
                out.push(ESC);
            }
            out.push(code);
            return;
        }
    }
    let mut buf = [0; 4];
    let text = event.printable_text().unwrap_or_else(|| ch.encode_utf8(&mut buf));
    if alt {
        out.push(ESC);
    }
    out.extend_from_slice(text.as_bytes());
}

/// The C0 control Ctrl+`ch` sends (xterm), if any.
fn control_code(ch: char) -> Option<u8> {
    let byte = u8::try_from(ch).ok()?;
    match byte {
        b'@' | b' ' | b'2' => Some(NUL),
        b'a'..=b'z' => Some(byte - b'a' + CTRL_A),
        b'[' | b'3' => Some(ESC),
        b'\\' | b'4' => Some(FS),
        b']' | b'5' => Some(GS),
        b'^' | b'6' => Some(RS),
        b'_' | b'7' | b'/' => Some(US),
        b'8' | b'?' => Some(DEL),
        _ => None,
    }
}

/// The final byte of a keypad key in application keypad mode (xterm: `SS3 p` for 0, ...).
fn keypad_final(ch: char) -> Option<u8> {
    match ch {
        '0'..='9' => u8::try_from(ch).ok().map(|digit| digit - b'0' + b'p'),
        '.' => Some(b'n'),
        '+' => Some(b'k'),
        '-' => Some(b'm'),
        '*' => Some(b'j'),
        '/' => Some(b'o'),
        '=' => Some(b'X'),
        ',' => Some(b'l'),
        _ => None,
    }
}

/// The DEL Backspace sends, and the BS it sends with Ctrl (xterm `backarrowKey`).
const DEL: u8 = 0x7F;
const BS: u8 = 0x08;
/// The `SS3` final byte of the keypad's Enter in application keypad mode (xterm: `SS3 M`).
const KEYPAD_ENTER_FINAL: u8 = b'M';
/// The keypad's 5 without Num Lock (Begin): `CSI E` (xterm).
const BEGIN_FINAL: u8 = b'E';

/// Whether the cursor keys send their normal or application sequences (DECCKM).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum CursorKeys {
    /// `CSI X`.
    Normal,
    /// `SS3 X`.
    Application,
}

fn named_key(event: &KeyEvent<'_>, key: NamedKey, modes: LegacyModes, out: &mut Vec<u8>) {
    let held = event.modifiers;
    match key {
        NamedKey::Enter if event.location == KeyLocation::Numpad && modes.app_keypad => {
            prefix_alt(held, out);
            out.extend_from_slice(SS3);
            out.push(KEYPAD_ENTER_FINAL);
        }
        NamedKey::Enter => {
            prefix_alt(held, out);
            out.extend_from_slice(if modes.newline { b"\r\n" } else { b"\r" });
        }
        NamedKey::Tab if held.contains(Modifiers::SHIFT) => {
            prefix_alt(held, out);
            out.extend_from_slice(CSI);
            out.push(b'Z');
        }
        NamedKey::Tab => {
            prefix_alt(held, out);
            out.push(b'\t');
        }
        NamedKey::Backspace => {
            prefix_alt(held, out);
            out.push(if held.contains(Modifiers::CTRL) { BS } else { DEL });
        }
        NamedKey::Escape => {
            prefix_alt(held, out);
            out.push(ESC);
        }
        _ => {
            let cursor_keys =
                if modes.app_cursor { CursorKeys::Application } else { CursorKeys::Normal };
            if let Some(sequence) = function_sequence(key) {
                sequence.write(held, cursor_keys, out);
            }
        }
    }
}

/// ESC before the key when Alt is held (xterm `metaSendsEscape`).
fn prefix_alt(held: Modifiers, out: &mut Vec<u8>) {
    if held.contains(Modifiers::ALT) {
        out.push(ESC);
    }
}

/// How a function key is sent.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Sequence {
    /// `CSI X` (`SS3 X` in application cursor mode), `CSI 1 ; m X` with modifiers.
    Cursor(u8),
    /// `SS3 X` without modifiers, `CSI 1 ; m X` with (F1–F4).
    Ss3(u8),
    /// `CSI X`, `CSI 1 ; m X` with modifiers, in either cursor mode (Begin).
    Csi(u8),
    /// `CSI n ~`, `CSI n ; m ~`.
    Tilde(u16),
}

impl Sequence {
    fn write(self, held: Modifiers, cursor_keys: CursorKeys, out: &mut Vec<u8>) {
        let param = held.param();
        match self {
            Self::Cursor(code) | Self::Ss3(code) | Self::Csi(code) if held.is_empty() => {
                let ss3 = matches!(self, Self::Ss3(_))
                    || (matches!(self, Self::Cursor(_)) && cursor_keys == CursorKeys::Application);
                out.extend_from_slice(if ss3 { SS3 } else { CSI });
                out.push(code);
            }
            Self::Cursor(code) | Self::Ss3(code) | Self::Csi(code) => {
                out.extend_from_slice(CSI);
                out.extend_from_slice(b"1;");
                write_number(out, param);
                out.push(code);
            }
            Self::Tilde(number) => {
                out.extend_from_slice(CSI);
                write_number(out, u32::from(number));
                if !held.is_empty() {
                    out.push(b';');
                    write_number(out, param);
                }
                out.push(b'~');
            }
        }
    }
}

/// `CSI n ~` numbers of the editing keys (VT220).
const INSERT_TILDE: u16 = 2;
const DELETE_TILDE: u16 = 3;
const PAGE_UP_TILDE: u16 = 5;
const PAGE_DOWN_TILDE: u16 = 6;
/// `CSI n ~` numbers of F5–F20 (VT220, xterm ctlseqs "VT220-Style Function Keys"; the numbering
/// skips 16, 22, 27 and 30). xterm has no codes past F20, so F21–F35 send nothing here (the kitty
/// protocol numbers them).
const F5_TO_F20_TILDE: [u16; 16] = [15, 17, 18, 19, 20, 21, 23, 24, 25, 26, 28, 29, 31, 32, 33, 34];
/// The first function key with a `CSI n ~` code.
const FIRST_TILDE_F: u8 = 5;

/// The xterm sequence of a function key, if it has one.
pub(crate) fn function_sequence(key: NamedKey) -> Option<Sequence> {
    let sequence = match key {
        NamedKey::Up => Sequence::Cursor(b'A'),
        NamedKey::Down => Sequence::Cursor(b'B'),
        NamedKey::Right => Sequence::Cursor(b'C'),
        NamedKey::Left => Sequence::Cursor(b'D'),
        NamedKey::Home => Sequence::Cursor(b'H'),
        NamedKey::End => Sequence::Cursor(b'F'),
        NamedKey::Begin => Sequence::Csi(BEGIN_FINAL),
        NamedKey::Insert => Sequence::Tilde(INSERT_TILDE),
        NamedKey::Delete => Sequence::Tilde(DELETE_TILDE),
        NamedKey::PageUp => Sequence::Tilde(PAGE_UP_TILDE),
        NamedKey::PageDown => Sequence::Tilde(PAGE_DOWN_TILDE),
        NamedKey::F(1) => Sequence::Ss3(b'P'),
        NamedKey::F(2) => Sequence::Ss3(b'Q'),
        NamedKey::F(3) => Sequence::Ss3(b'R'),
        NamedKey::F(4) => Sequence::Ss3(b'S'),
        NamedKey::F(n) => Sequence::Tilde(f_tilde(n)?),
        _ => return None,
    };
    Some(sequence)
}

/// The `CSI n ~` number of F5–F20.
pub(crate) fn f_tilde(n: u8) -> Option<u16> {
    F5_TO_F20_TILDE.get(usize::from(n.checked_sub(FIRST_TILDE_F)?)).copied()
}
