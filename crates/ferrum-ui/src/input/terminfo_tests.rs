//! `xterm-ferrum` (`FR-TERM-001`) names the bytes the keys send.

use ferrum_proto::{Modes, TerminalModes};
use ferrum_testkit::terminfo;

use super::*;

/// What `event` sends to a program that set the keypad up (`smkx`), as terminfo assumes.
fn sent(event: &KeyEvent<'_>) -> Vec<u8> {
    let modes = Modes(Modes::APP_CURSOR.0 | Modes::APP_KEYPAD.0);
    let mut out = Vec::new();
    let modes = TerminalModes { modes, kitty_keyboard: 0 };
    encode_key(event, modes, KittyKeyboard::Enabled, &mut out);
    out
}

/// The modifiers of xterm's number (`kUP3`), which is one more than their sum.
fn modifiers(number: u8) -> Modifiers {
    let of = [(1, Modifiers::SHIFT), (2, Modifiers::ALT), (4, Modifiers::CTRL)];
    let held = of.into_iter().filter(|(bit, _)| (number - 1) & bit != 0);
    held.fold(Modifiers::NONE, |all, (_, one)| all.with(one))
}

fn press(key: NamedKey, number: u8) -> KeyEvent<'static> {
    KeyEvent::press(Key::Named(key), modifiers(number))
}

/// The key of a name such as `kDC5` or `kf27`.
fn key_of(name: &str) -> Option<KeyEvent<'static>> {
    if let Some(number) = name.strip_prefix("kf") {
        // Twelve keys, then the same with Shift, Ctrl, Ctrl+Shift, Alt and Alt+Shift.
        let number = number.parse::<u8>().ok()? - 1;
        let modifier = *[1, 2, 5, 6, 3, 4].get(usize::from(number / 12))?;
        return Some(press(NamedKey::F(number % 12 + 1), modifier));
    }
    let shifted = [
        ("kUP", NamedKey::Up),
        ("kDN", NamedKey::Down),
        ("kLFT", NamedKey::Left),
        ("kRIT", NamedKey::Right),
        ("kHOM", NamedKey::Home),
        ("kEND", NamedKey::End),
        ("kIC", NamedKey::Insert),
        ("kDC", NamedKey::Delete),
        ("kPRV", NamedKey::PageUp),
        ("kNXT", NamedKey::PageDown),
        ("kri", NamedKey::Up),
        ("kind", NamedKey::Down),
        ("kcbt", NamedKey::Tab),
    ];
    let shifted =
        shifted.into_iter().find_map(|(start, key)| Some((key, name.strip_prefix(start)?)));
    if let Some((key, number)) = shifted {
        return Some(press(key, if number.is_empty() { 2 } else { number.parse().ok()? }));
    }
    plain_key_of(name)
}

/// The key of a name without modifiers.
fn plain_key_of(name: &str) -> Option<KeyEvent<'static>> {
    let plain = [
        ("kcuu1", NamedKey::Up),
        ("kcud1", NamedKey::Down),
        ("kcub1", NamedKey::Left),
        ("kcuf1", NamedKey::Right),
        ("khome", NamedKey::Home),
        ("kend", NamedKey::End),
        ("kich1", NamedKey::Insert),
        ("kdch1", NamedKey::Delete),
        ("kpp", NamedKey::PageUp),
        ("knp", NamedKey::PageDown),
        ("kbs", NamedKey::Backspace),
        ("kbeg", NamedKey::Begin),
        ("kp5", NamedKey::Begin),
        ("kent", NamedKey::Enter),
    ];
    let numpad = |event| KeyEvent { location: KeyLocation::Numpad, ..event };
    if let Some((name, key)) = plain.into_iter().find(|(known, _)| *known == name) {
        let event = press(key, 1);
        return Some(if name == "kent" { numpad(event) } else { event });
    }
    let typed = [
        ("ka1", "7"),
        ("ka2", "8"),
        ("ka3", "9"),
        ("kb1", "4"),
        ("kb2", "5"),
        ("kb3", "6"),
        ("kc1", "1"),
        ("kc2", "2"),
        ("kc3", "3"),
        ("kpZRO", "0"),
        ("kpADD", "+"),
        ("kpSUB", "-"),
        ("kpMUL", "*"),
        ("kpDIV", "/"),
        ("kpDOT", "."),
        ("kpCMA", ","),
    ];
    let typed = typed.into_iter().find(|(known, _)| *known == name);
    typed.map(|(_, text)| numpad(KeyEvent::typed(text, Modifiers::NONE)))
}

#[test]
fn every_key_of_the_entry_sends_what_it_says() {
    let caps = terminfo::strings();
    let reports = ["kmous", "kxIN", "kxOUT"]; // the mouse and the focus, no keys
    let keys = caps.iter().filter(|(name, _)| name.starts_with('k') && !reports.contains(*name));
    let mut count = 0;
    for (name, bytes) in keys {
        let event = key_of(name).unwrap_or_else(|| panic!("{name}: which key?"));
        assert_eq!(sent(&event), *bytes, "{name}");
        count += 1;
    }
    assert!(count > 130, "{count}");
}
