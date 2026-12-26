//! Encoding tests, with small decoders for the round trips of `docs/08` §6 item 4 (legacy, SGR
//! mouse, kitty keyboard protocol levels).

use ferrum_proto::{Modes, TerminalModes};

use super::*;

fn modes(bits: Modes, kitty: u8) -> TerminalModes {
    TerminalModes { modes: bits, kitty_keyboard: kitty }
}

fn key(event: &KeyEvent<'_>, modes: TerminalModes) -> Vec<u8> {
    let mut out = Vec::new();
    encode_key(event, modes, KittyKeyboard::Enabled, &mut out);
    out
}

fn legacy(event: &KeyEvent<'_>) -> Vec<u8> {
    key(event, TerminalModes::default())
}

fn named(key: NamedKey, mods: Modifiers) -> KeyEvent<'static> {
    KeyEvent::press(Key::Named(key), mods)
}

#[test]
fn text_and_control_keys_in_the_legacy_encoding() {
    assert_eq!(legacy(&KeyEvent::typed("a", Modifiers::NONE)), b"a");
    assert_eq!(legacy(&KeyEvent::typed("A", Modifiers::SHIFT)), b"A");
    assert_eq!(legacy(&KeyEvent::typed("é", Modifiers::NONE)), "é".as_bytes());
    assert_eq!(legacy(&KeyEvent::typed("c", Modifiers::CTRL)), b"\x03");
    assert_eq!(legacy(&KeyEvent::typed("C", Modifiers::CTRL.with(Modifiers::SHIFT))), b"\x03");
    assert_eq!(legacy(&KeyEvent::typed("[", Modifiers::CTRL)), b"\x1b");
    assert_eq!(legacy(&KeyEvent::typed(" ", Modifiers::CTRL)), b"\x00");
    assert_eq!(legacy(&KeyEvent::typed("x", Modifiers::ALT)), b"\x1bx");
    assert_eq!(legacy(&KeyEvent::typed("d", Modifiers::CTRL.with(Modifiers::ALT))), b"\x1b\x04");
    assert_eq!(legacy(&KeyEvent::typed("r", Modifiers::SUPER)), b"", "Cmd+R types no r");
    assert_eq!(legacy(&named(NamedKey::Enter, Modifiers::NONE)), b"\r");
    assert_eq!(legacy(&named(NamedKey::Backspace, Modifiers::NONE)), b"\x7f");
    assert_eq!(legacy(&named(NamedKey::Backspace, Modifiers::CTRL)), b"\x08");
    assert_eq!(legacy(&named(NamedKey::Tab, Modifiers::SHIFT)), b"\x1b[Z");
    assert_eq!(legacy(&named(NamedKey::Escape, Modifiers::NONE)), b"\x1b");
    let lnm = modes(Modes::LINE_FEED_NEWLINE, 0);
    assert_eq!(key(&named(NamedKey::Enter, Modifiers::NONE), lnm), b"\r\n");
}

#[test]
fn function_keys_follow_xterm_and_the_cursor_mode() {
    assert_eq!(legacy(&named(NamedKey::Up, Modifiers::NONE)), b"\x1b[A");
    let app = modes(Modes::APP_CURSOR, 0);
    assert_eq!(key(&named(NamedKey::Up, Modifiers::NONE), app), b"\x1bOA");
    assert_eq!(key(&named(NamedKey::Home, Modifiers::NONE), app), b"\x1bOH");
    assert_eq!(key(&named(NamedKey::Left, Modifiers::CTRL), app), b"\x1b[1;5D");
    assert_eq!(legacy(&named(NamedKey::End, Modifiers::SHIFT)), b"\x1b[1;2F");
    assert_eq!(legacy(&named(NamedKey::Delete, Modifiers::NONE)), b"\x1b[3~");
    assert_eq!(legacy(&named(NamedKey::PageUp, Modifiers::ALT)), b"\x1b[5;3~");
    assert_eq!(legacy(&named(NamedKey::F(1), Modifiers::NONE)), b"\x1bOP");
    assert_eq!(legacy(&named(NamedKey::F(4), Modifiers::CTRL)), b"\x1b[1;5S");
    assert_eq!(legacy(&named(NamedKey::F(5), Modifiers::NONE)), b"\x1b[15~");
    assert_eq!(legacy(&named(NamedKey::F(6), Modifiers::NONE)), b"\x1b[17~");
    assert_eq!(legacy(&named(NamedKey::F(10), Modifiers::NONE)), b"\x1b[21~");
    assert_eq!(legacy(&named(NamedKey::F(11), Modifiers::NONE)), b"\x1b[23~");
    assert_eq!(legacy(&named(NamedKey::F(12), Modifiers::SHIFT)), b"\x1b[24;2~");
    assert_eq!(legacy(&named(NamedKey::F(13), Modifiers::NONE)), b"\x1b[25~");
    assert_eq!(legacy(&named(NamedKey::F(17), Modifiers::SHIFT)), b"\x1b[31;2~");
    assert_eq!(legacy(&named(NamedKey::F(20), Modifiers::NONE)), b"\x1b[34~");
    assert_eq!(legacy(&named(NamedKey::F(21), Modifiers::NONE)), b"", "xterm has no F21");
    assert_eq!(legacy(&named(NamedKey::Begin, Modifiers::NONE)), b"\x1b[E");
    assert_eq!(legacy(&named(NamedKey::Shift, Modifiers::SHIFT)), b"");
}

#[test]
fn the_keypad_uses_ss3_in_application_mode() {
    let digit = KeyEvent { location: KeyLocation::Numpad, ..KeyEvent::typed("7", Modifiers::NONE) };
    assert_eq!(legacy(&digit), b"7");
    assert_eq!(key(&digit, modes(Modes::APP_KEYPAD, 0)), b"\x1bOw");
    let enter =
        KeyEvent { location: KeyLocation::Numpad, ..named(NamedKey::Enter, Modifiers::NONE) };
    assert_eq!(legacy(&enter), b"\r");
    assert_eq!(key(&enter, modes(Modes::APP_KEYPAD, 0)), b"\x1bOM");
}

#[test]
fn kitty_keypad_keys_without_text_have_their_own_codes() {
    let level = modes(Modes::default(), DISAMBIGUATE);
    let pad = |key| KeyEvent { location: KeyLocation::Numpad, ..named(key, Modifiers::NONE) };
    assert_eq!(key(&pad(NamedKey::Enter), level), b"\x1b[57414u");
    assert_eq!(key(&pad(NamedKey::Left), level), b"\x1b[57417u");
    assert_eq!(key(&pad(NamedKey::Down), level), b"\x1b[57420u");
    assert_eq!(key(&pad(NamedKey::Home), level), b"\x1b[57423u");
    assert_eq!(key(&pad(NamedKey::Delete), level), b"\x1b[57426u");
    assert_eq!(key(&pad(NamedKey::Begin), level), b"\x1b[57427u");
    assert_eq!(key(&named(NamedKey::Enter, Modifiers::NONE), level), b"\r", "the main Enter");
}

#[test]
fn releases_send_nothing_without_kitty_events() {
    let release = KeyEvent { state: KeyState::Released, ..KeyEvent::typed("a", Modifiers::NONE) };
    assert_eq!(legacy(&release), b"");
    assert_eq!(key(&release, modes(Modes::default(), DISAMBIGUATE)), b"");
}

#[test]
fn the_kitty_setting_off_keeps_the_legacy_encoding() {
    let mut out = Vec::new();
    let kitty = modes(Modes::default(), DISAMBIGUATE);
    encode_key(&named(NamedKey::Escape, Modifiers::NONE), kitty, KittyKeyboard::Disabled, &mut out);
    assert_eq!(out, b"\x1b");
}

#[test]
fn kitty_disambiguate_escapes_only_ambiguous_keys() {
    let level = modes(Modes::default(), DISAMBIGUATE);
    assert_eq!(key(&named(NamedKey::Escape, Modifiers::NONE), level), b"\x1b[27u");
    assert_eq!(key(&KeyEvent::typed("c", Modifiers::CTRL), level), b"\x1b[99;5u");
    assert_eq!(key(&KeyEvent::typed("x", Modifiers::ALT), level), b"\x1b[120;3u");
    assert_eq!(key(&KeyEvent::typed("a", Modifiers::NONE), level), b"a");
    assert_eq!(key(&KeyEvent::typed("A", Modifiers::SHIFT), level), b"A");
    assert_eq!(key(&named(NamedKey::Enter, Modifiers::NONE), level), b"\r");
    assert_eq!(key(&named(NamedKey::Enter, Modifiers::SHIFT), level), b"\x1b[13;2u");
    assert_eq!(key(&named(NamedKey::Up, Modifiers::NONE), level), b"\x1b[A");
    assert_eq!(key(&named(NamedKey::Up, Modifiers::CTRL), level), b"\x1b[1;5A");
    assert_eq!(key(&named(NamedKey::F(3), Modifiers::NONE), level), b"\x1b[13~");
    assert_eq!(key(&named(NamedKey::F(13), Modifiers::NONE), level), b"\x1b[57376u");
    assert_eq!(key(&named(NamedKey::Shift, Modifiers::SHIFT), level), b"");
    let kp_enter =
        KeyEvent { location: KeyLocation::Numpad, ..named(NamedKey::Enter, Modifiers::CTRL) };
    assert_eq!(key(&kp_enter, level), b"\x1b[57414;5u");
}

#[test]
fn kitty_event_types_and_all_keys() {
    let events = modes(Modes::default(), DISAMBIGUATE | REPORT_EVENTS);
    let repeat = KeyEvent { state: KeyState::Repeated, ..KeyEvent::typed("c", Modifiers::CTRL) };
    assert_eq!(key(&repeat, events), b"\x1b[99;5:2u");
    let release = KeyEvent { state: KeyState::Released, ..named(NamedKey::Up, Modifiers::NONE) };
    assert_eq!(key(&release, events), b"\x1b[1;1:3A");
    let text_release =
        KeyEvent { state: KeyState::Released, ..KeyEvent::typed("a", Modifiers::NONE) };
    assert_eq!(key(&text_release, events), b"", "text keys have no release without flag 8");

    let all = modes(Modes::default(), DISAMBIGUATE | REPORT_ALL);
    assert_eq!(key(&KeyEvent::typed("a", Modifiers::NONE), all), b"\x1b[97u");
    assert_eq!(key(&KeyEvent::typed("A", Modifiers::SHIFT), all), b"\x1b[97;2u");
    assert_eq!(key(&named(NamedKey::Enter, Modifiers::NONE), all), b"\x1b[13u");
    let left_shift =
        KeyEvent { location: KeyLocation::Left, ..named(NamedKey::Shift, Modifiers::SHIFT) };
    assert_eq!(key(&left_shift, all), b"\x1b[57441;2u");
    let right_ctrl =
        KeyEvent { location: KeyLocation::Right, ..named(NamedKey::Control, Modifiers::CTRL) };
    assert_eq!(key(&right_ctrl, all), b"\x1b[57448;5u");
}

#[test]
fn kitty_locks_are_sent_with_keys_without_text_or_under_flag_8() {
    let locks = Modifiers::CAPS_LOCK.with(Modifiers::NUM_LOCK);
    let locked = |event| KeyEvent { locks, ..event };
    let level = modes(Modes::default(), DISAMBIGUATE);
    assert_eq!(key(&locked(named(NamedKey::Up, Modifiers::NONE)), level), b"\x1b[1;193A");
    assert_eq!(key(&locked(named(NamedKey::Escape, Modifiers::NONE)), level), b"\x1b[27;193u");
    assert_eq!(key(&locked(KeyEvent::typed("c", Modifiers::CTRL)), level), b"\x1b[99;5u");
    assert_eq!(key(&locked(KeyEvent::typed("A", Modifiers::NONE)), level), b"A");
    assert_eq!(key(&locked(named(NamedKey::Enter, Modifiers::NONE)), level), b"\r");
    assert_eq!(key(&locked(named(NamedKey::Enter, Modifiers::SHIFT)), level), b"\x1b[13;2u");
    assert_eq!(legacy(&locked(named(NamedKey::Up, Modifiers::CTRL))), b"\x1b[1;5A");
    let all = modes(Modes::default(), REPORT_ALL);
    let caps = KeyEvent { locks: Modifiers::CAPS_LOCK, ..KeyEvent::typed("A", Modifiers::NONE) };
    assert_eq!(key(&caps, all), b"\x1b[97;65u");
}

#[test]
fn kitty_modifier_lock_and_media_keys() {
    let level = modes(Modes::default(), DISAMBIGUATE);
    let all = modes(Modes::default(), REPORT_ALL);
    for (named_key, code) in [
        (NamedKey::CapsLock, "57358"),
        (NamedKey::ScrollLock, "57359"),
        (NamedKey::NumLock, "57360"),
        (NamedKey::Hyper, "57445"),
        (NamedKey::Meta, "57446"),
        (NamedKey::AltGraph, "57453"),
    ] {
        let event = named(named_key, Modifiers::NONE);
        assert_eq!(key(&event, level), b"", "{named_key:?} is a modifier: flag 8 only");
        assert_eq!(key(&event, all), format!("\x1b[{code}u").as_bytes());
    }
    let right = KeyEvent { location: KeyLocation::Right, ..named(NamedKey::Meta, Modifiers::NONE) };
    assert_eq!(key(&right, all), b"\x1b[57452u");
    let media = |key| named(NamedKey::Media(key), Modifiers::NONE);
    assert_eq!(key(&media(MediaKey::Play), level), b"\x1b[57428u");
    assert_eq!(key(&media(MediaKey::MuteVolume), level), b"\x1b[57440u");
    assert_eq!(legacy(&media(MediaKey::Play)), b"");
}

#[test]
fn kitty_alternates_and_text() {
    let alternates = modes(Modes::default(), DISAMBIGUATE | REPORT_ALTERNATES | REPORT_ALL);
    assert_eq!(key(&KeyEvent::typed("A", Modifiers::SHIFT), alternates), b"\x1b[97:65;2u");
    let cyrillic = KeyEvent { base: Some('a'), ..KeyEvent::typed("ф", Modifiers::CTRL) };
    assert_eq!(key(&cyrillic, alternates), b"\x1b[1092::97;5u");
    let text = modes(Modes::default(), REPORT_ALL | REPORT_TEXT);
    assert_eq!(key(&KeyEvent::typed("A", Modifiers::SHIFT), text), b"\x1b[97;2;65u");
    assert_eq!(key(&KeyEvent::typed("é", Modifiers::NONE), text), b"\x1b[233;1;233u");
}

/// A decoded `CSI` sequence: parameters split on `;`, sub-parameters on `:`.
fn parse_csi(bytes: &[u8]) -> (Vec<Vec<u32>>, u8) {
    let body = bytes.strip_prefix(b"\x1b[").unwrap();
    let (&last, params) = body.split_last().unwrap();
    let text = std::str::from_utf8(params).unwrap();
    let fields = text
        .split(';')
        .map(|field| field.split(':').map(|part| part.parse().unwrap_or(0)).collect())
        .collect();
    (fields, last)
}

#[test]
fn kitty_round_trips_at_every_level() {
    let mods_cases = [
        Modifiers::CTRL,
        Modifiers::ALT,
        Modifiers::CTRL.with(Modifiers::ALT),
        Modifiers::CTRL.with(Modifiers::SHIFT).with(Modifiers::SUPER),
    ];
    for flags in 1..32_u8 {
        let level = modes(Modes::default(), flags | DISAMBIGUATE);
        for mods in mods_cases {
            for ch in ['a', 'z', '1', '[', 'é'] {
                let mut buf = [0; 4];
                let event = KeyEvent::typed(ch.encode_utf8(&mut buf), mods);
                let bytes = key(&event, level);
                let (fields, last) = parse_csi(&bytes);
                assert_eq!(last, b'u', "{flags} {ch}");
                assert_eq!(fields[0][0], u32::from(ch), "{flags} {ch}");
                assert_eq!(fields[1][0], u32::from(mods.bits()) + 1, "{flags} {ch}");
            }
        }
    }
}

#[test]
fn legacy_modifier_parameters_round_trip() {
    for bits in 1..16_u8 {
        let mut mods = Modifiers::NONE;
        for (bit, modifier) in [
            (1, Modifiers::SHIFT),
            (2, Modifiers::ALT),
            (4, Modifiers::CTRL),
            (8, Modifiers::SUPER),
        ] {
            if bits & bit != 0 {
                mods = mods.with(modifier);
            }
        }
        for (key, last) in
            [(NamedKey::Right, b'C'), (NamedKey::Insert, b'~'), (NamedKey::F(2), b'Q')]
        {
            let (fields, final_byte) = parse_csi(&legacy(&named(key, mods)));
            assert_eq!(final_byte, last);
            assert_eq!(fields[1][0], u32::from(bits) + 1);
        }
    }
}

fn mouse(action: MouseAction, col: u16, row: u16, mods: Modifiers, bits: Modes) -> Vec<u8> {
    let mut out = Vec::new();
    let event = MouseEvent { action, col, row, modifiers: mods };
    assert!(encode_mouse(&event, modes(bits, 0), &mut out));
    out
}

#[test]
fn mouse_reports_follow_the_tracking_mode() {
    let press = MouseAction::Press(MouseButton::Left);
    let release = MouseAction::Release(MouseButton::Left);
    let drag = MouseAction::Motion(Some(MouseButton::Left));
    let hover = MouseAction::Motion(None);
    assert_eq!(mouse(press, 0, 0, Modifiers::NONE, Modes::MOUSE_X10), b"\x1b[M !!");
    assert_eq!(mouse(release, 0, 0, Modifiers::NONE, Modes::MOUSE_X10), b"");
    assert_eq!(
        mouse(press, 9, 4, Modifiers::CTRL, Modes::MOUSE_X10),
        b"\x1b[M *%",
        "X10 drops mods"
    );
    assert_eq!(mouse(release, 0, 0, Modifiers::NONE, Modes::MOUSE_NORMAL), b"\x1b[M#!!");
    assert_eq!(mouse(drag, 0, 0, Modifiers::NONE, Modes::MOUSE_NORMAL), b"");
    assert_eq!(mouse(drag, 1, 1, Modifiers::NONE, Modes::MOUSE_BUTTON), b"\x1b[M@\"\"");
    assert_eq!(mouse(hover, 1, 1, Modifiers::NONE, Modes::MOUSE_BUTTON), b"");
    assert_eq!(mouse(hover, 1, 1, Modifiers::NONE, Modes::MOUSE_ANY), b"\x1b[MC\"\"");
    let wheel = MouseAction::Press(MouseButton::WheelUp);
    assert_eq!(mouse(wheel, 0, 0, Modifiers::SHIFT, Modes::MOUSE_NORMAL), b"\x1b[Md!!");
    assert_eq!(mouse(press, 300, 0, Modifiers::NONE, Modes::MOUSE_NORMAL), b"", "past 223");
    let mut out = Vec::new();
    let untracked = MouseEvent { action: press, col: 0, row: 0, modifiers: Modifiers::NONE };
    assert!(!encode_mouse(&untracked, TerminalModes::default(), &mut out));
}

#[test]
fn sgr_mouse_round_trips() {
    let sgr = Modes(Modes::MOUSE_ANY.0 | Modes::MOUSE_SGR.0);
    let buttons =
        [MouseButton::Left, MouseButton::Middle, MouseButton::Right, MouseButton::WheelDown];
    for button in buttons {
        for (col, row) in [(0, 0), (299, 99), (u16::MAX - 1, 7)] {
            for mods in [Modifiers::NONE, Modifiers::SHIFT.with(Modifiers::CTRL)] {
                let bytes = mouse(MouseAction::Press(button), col, row, mods, sgr);
                let body = bytes.strip_prefix(b"\x1b[<").unwrap();
                let (fields, last) = parse_csi(&[b"\x1b[".as_slice(), body].concat());
                assert_eq!(last, b'M');
                let code = fields[0][0];
                assert_eq!(code & !(4 | 16), u32::from(button.code()));
                assert_eq!(code & 4 != 0, mods.contains(Modifiers::SHIFT));
                assert_eq!(fields[1][0], u32::from(col) + 1);
                assert_eq!(fields[2][0], u32::from(row) + 1);
            }
        }
    }
    let release = mouse(MouseAction::Release(MouseButton::Right), 2, 3, Modifiers::NONE, sgr);
    assert_eq!(release, b"\x1b[<2;3;4m");
}

#[test]
fn focus_and_alternate_scroll() {
    let mut out = Vec::new();
    encode_focus(Focus::Gained, TerminalModes::default(), &mut out);
    assert_eq!(out, b"");
    encode_focus(Focus::Lost, modes(Modes::FOCUS_REPORTING, 0), &mut out);
    assert_eq!(out, b"\x1b[O");
    out.clear();
    encode_alternate_scroll(
        ScrollDirection::Down,
        3,
        modes(Modes::APP_CURSOR, DISAMBIGUATE),
        &mut out,
    );
    assert_eq!(out, b"\x1bOB\x1bOB\x1bOB");
}

#[test]
fn numbers_are_written_in_decimal() {
    for value in [0, 7, 10, 57_441, u32::MAX] {
        let mut out = Vec::new();
        write_number(&mut out, value);
        assert_eq!(out, value.to_string().as_bytes());
    }
}
