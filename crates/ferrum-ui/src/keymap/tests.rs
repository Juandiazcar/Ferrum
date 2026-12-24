//! The defaults of every platform, the entries of the user and other layouts.

use super::*;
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
    assert_eq!(keymap.lookup(&KeyEvent::typed("-", Modifiers::CTRL)), Some(Command::FontSmaller));
    assert!(!keymap.is_bound(Command::ZoomPane), "an unknown key name is unbound (and logged)");
    let alt_space = press(Key::Char(' '), Modifiers::ALT);
    assert_eq!(other.lookup(&alt_space), Some(Command::WindowMenu));
    let mac = Keymap::new(Platform::Mac, &Keybindings::default());
    assert_eq!(mac.lookup(&alt_space), None, "docs/09 §1.1: Windows/Linux only");
    let quick = press(Key::Char('p'), Modifiers::CTRL);
    assert_eq!(other.lookup(&quick), Some(Command::QuickSwitch), "FR-PROJ-006: Ctrl/Cmd+P");
}

#[test]
fn a_chord_has_one_action() {
    let binding = |action: &str, keys: &str| {
        UserBinding::new(ActionName::try_from(action.to_owned()).unwrap(), Chord::parse(keys))
    };
    let mut user = Keybindings::default();
    user.bindings = vec![binding("zoom_pane", "Ctrl+Alt+Z")];
    let mut chords = Chords::new(Platform::Other, &user);
    assert!(!chords.claim(&binding("copy", "Alt+Ctrl+z")), "the user's, however written");
    assert!(!chords.claim(&binding("copy", "Ctrl+Shift+T")), "a default");
    assert!(chords.claim(&binding("new_session", "Ctrl+Shift+T")), "its own");
    assert!(chords.claim(&binding("copy", "Ctrl+Alt+Return")));
    assert!(!chords.claim(&binding("paste", "Ctrl+Alt+Enter")), "one that was just added");
    assert!(chords.claim(&binding("paste", "")), "unbound");
}

#[test]
fn a_file_of_shortcuts_gives_no_keys_twice() {
    let binding = |action: &str, keys: &str| {
        UserBinding::new(ActionName::try_from(action.to_owned()).unwrap(), Chord::parse(keys))
    };
    let mut file = Keybindings::default();
    file.bindings = vec![
        binding("zoom_pane", "Ctrl+Shift+T"), // the default of New session
        binding("copy", "Ctrl+Alt+1"),
        binding("copy", "Ctrl+Alt+Y"), // the last one counts
        binding("paste", "Alt+Ctrl+y"),
        binding("find", "Ctrl+Shift+C"), // free: copy has another one now
        binding("from_the_future", "Ctrl+Alt+Y"),
    ];
    let (kept, left_out) = without_conflicts(Platform::Other, &file);
    assert_eq!(left_out, 2);
    let names: Vec<_> = kept.bindings.iter().map(|b| b.action.as_str()).collect();
    assert_eq!(names, ["from_the_future", "copy", "find"], "the others have their default");
    file.bindings.push(binding("toggle_sidebar", "Ctrl+Shift+V")); // the default of paste
    let (kept, _) = without_conflicts(Platform::Other, &file);
    assert!(kept.bindings.contains(&binding("paste", "")), "no keys are left for it");
    let keymap = Keymap::new(Platform::Other, &kept);
    for info in COMMANDS {
        assert_eq!(keymap.runs_instead(info.command), None, "{}", info.name);
    }
}

/// Every action's default, so an import leaves out a binding that would take one of them.
#[test]
fn every_default_chord_is_taken() {
    for platform in [Platform::Other, Platform::Mac] {
        let mut chords = Chords::new(platform, &Keybindings::default());
        for info in COMMANDS {
            let chord = if platform == Platform::Mac { info.chord_mac } else { info.chord };
            let action = ActionName::try_from("another_action".to_owned()).unwrap();
            let is_free = chords.claim(&UserBinding::new(action, Chord::parse(chord)));
            assert_eq!(is_free, chord.is_empty(), "{platform:?} {}", info.name);
        }
    }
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
    assert_eq!(other.lookup(&press(Key::Char('3'), Modifiers::ALT)), Some(Command::GoToSession(3)));
    let tab = press(Key::Named(NamedKey::Tab), ctrl_shift);
    assert_eq!(mac.lookup(&tab), Some(Command::PreviousSession));
}

#[test]
fn shifted_symbols_match_and_releases_do_not() {
    let keymap = Keymap::new(Platform::Other, &Keybindings::default());
    let plus = press(Key::Char('='), Modifiers::CTRL.with(Modifiers::SHIFT));
    assert_eq!(keymap.lookup(&plus), Some(Command::FontBigger));
    let release = KeyEvent { state: KeyState::Released, ..press(Key::Char('='), Modifiers::CTRL) };
    assert_eq!(keymap.lookup(&release), None);
}

/// `docs/09` §6 gives it to *Quick switch* and `FR-PROJ-006` gives that `Ctrl+P`: until the
/// maintainer chooses, no other command takes it.
#[test]
fn the_other_key_of_the_quick_switch_is_free() {
    let keymap = Keymap::new(Platform::Other, &Keybindings::default());
    let ctrl_shift = Modifiers::CTRL.with(Modifiers::SHIFT);
    assert_eq!(keymap.lookup(&press(Key::Char('o'), ctrl_shift)), None);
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
