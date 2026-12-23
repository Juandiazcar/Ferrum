//! Copy and paste commands, smart copy and the platform's clipboard buttons (`FR-UI-009`).

use super::*;

#[test]
fn copy_paste_and_the_selection_from_the_daemon() {
    let mut term = term();
    assert_eq!(term.event(&UiEvent::Key(pane_tests::press(Command::Copy))), [Action::Redraw]);
    term.select_daemon(Some(span((0, 4), (0, 8))));
    assert!(term.view.terminal().unwrap().has_selection());
    let out = term.event(&UiEvent::Key(pane_tests::press(Command::Copy)));
    let copy = Action::CopySelection { session: SESSION, board: ClipboardTarget::Clipboard };
    assert!(out.contains(&copy));
    let out = term.event(&UiEvent::Key(pane_tests::press(Command::Paste)));
    assert!(out.contains(&Action::Paste { session: SESSION, board: ClipboardTarget::Clipboard }));
    term.select_daemon(None);
    assert!(!term.view.terminal().unwrap().has_selection());
}

fn smart() -> Settings {
    let mut settings = Settings::default();
    settings.terminal.smart_copy = true;
    settings
}

/// `docs/09` §5: Ctrl+C copies a selection (`terminal.smart_copy`), else sends SIGINT; finding
/// 20: a held Ctrl+C that copied never becomes a SIGINT.
#[test]
fn smart_copy_copies_with_a_selection_and_its_repeats_do_nothing() {
    let mut term = term_with(&smart());
    let out = term.key("c", Modifiers::CTRL);
    assert_eq!(inputs(&out), [vec![3]], "no selection: SIGINT's byte");
    term.select_daemon(Some(span((0, 0), (0, 2))));
    let out = term.key("c", Modifiers::CTRL);
    assert!(out.contains(&COPY));
    assert_eq!(selects(&out), [SelectAction::Clear]);
    term.select_daemon(None);
    let held = KeyEvent { state: KeyState::Repeated, ..KeyEvent::typed("c", Modifiers::CTRL) };
    assert_eq!(inputs(&term.event(&UiEvent::Key(held))), Vec::<Vec<u8>>::new(), "still held");
    let up = KeyEvent { state: KeyState::Released, ..held };
    let _up = term.event(&UiEvent::Key(up));
    assert_eq!(inputs(&term.key("c", Modifiers::CTRL)), [vec![3]], "pressed again: SIGINT");
    let mut off = term_with(&Settings::default());
    off.select_daemon(Some(span((0, 0), (0, 2))));
    assert_eq!(inputs(&off.key("c", Modifiers::CTRL)), [vec![3]], "off: always the program's");
}

const COPY: Action = Action::CopySelection { session: SESSION, board: ClipboardTarget::Clipboard };
const PASTE: Action = Action::Paste { session: SESSION, board: ClipboardTarget::Clipboard };

/// `docs/09` §5, maintainer decision Q-51: on Windows, whatever `smart_copy` says, Ctrl+V pastes
/// when no TUI has grabbed it; elsewhere it is always the program's.
#[test]
fn ctrl_v_pastes_on_windows_only() {
    for settings in [Settings::default(), smart()] {
        let mut windows = Term::new(&settings, Modes::default(), ClipboardExtras::RightClick);
        assert!(windows.key("v", Modifiers::CTRL).contains(&PASTE));
        let mut tui = Term::new(&settings, Modes::ALT_SCREEN, ClipboardExtras::RightClick);
        assert_eq!(inputs(&tui.key("v", Modifiers::CTRL)), [vec![0x16]], "a TUI gets Ctrl+V");
        for extras in [ClipboardExtras::Primary, ClipboardExtras::None] {
            let mut other = Term::new(&settings, Modes::default(), extras);
            assert_eq!(inputs(&other.key("v", Modifiers::CTRL)), [vec![0x16]], "{extras:?}");
        }
    }
}

/// Finding 20: the keymap comes first, and Ctrl+Shift+C/V unbound is no smart key.
#[test]
fn a_rebound_chord_wins_over_the_smart_keys() {
    let mut user = Keybindings::default();
    let bind = |name: &str, chord: Option<&str>| {
        let name = ferrum_config::ActionName::try_from(name.to_owned()).unwrap();
        ferrum_config::Binding::new(name, chord.and_then(ferrum_config::Chord::parse))
    };
    user.bindings = vec![
        bind("copy", None),
        bind("paste", None),
        bind("toggle_sidebar", Some("Ctrl+Shift+C")),
        bind("minimize_window", Some("Ctrl+V")),
    ];
    let mut term = Term::new(&smart(), Modes::default(), ClipboardExtras::RightClick);
    term.view.keymap = Keymap::new(Platform::Other, &user);
    term.select_daemon(Some(span((0, 0), (0, 2))));
    let ctrl_shift = Modifiers::CTRL.with(Modifiers::SHIFT);
    let before = term.view.spec.sidebar;
    assert!(!term.key("C", ctrl_shift).contains(&COPY));
    assert_ne!(term.view.spec.sidebar, before, "the bound command ran");
    assert!(term.key("v", Modifiers::CTRL).contains(&Action::Minimize));
    assert!(!term.key("V", ctrl_shift).contains(&PASTE), "unbound: not the smart paste");
}

/// `docs/11` §5: the primary selection on Linux, the right-click on Windows, neither on macOS.
#[test]
fn the_platform_clipboard_buttons() {
    let mut linux = Term::new(&Settings::default(), Modes::default(), ClipboardExtras::Primary);
    let now = Instant::now();
    let _press = linux.press(PointerButton::Left, linux.at(1, 0), now);
    let _drag = linux.event(&UiEvent::PointerMoved(linux.at(4, 0)));
    let out = linux.release(PointerButton::Left, linux.at(4, 0));
    assert!(
        out.contains(&Action::CopySelection { session: SESSION, board: ClipboardTarget::Primary })
    );
    let out = linux.press(PointerButton::Middle, linux.at(1, 0), now);
    assert!(out.contains(&Action::Paste { session: SESSION, board: ClipboardTarget::Primary }));
    let mut windows =
        Term::new(&Settings::default(), Modes::default(), ClipboardExtras::RightClick);
    let out = windows.press(PointerButton::Right, windows.at(1, 0), now);
    assert!(out.contains(&Action::Paste { session: SESSION, board: ClipboardTarget::Clipboard }));
    windows.select_daemon(Some(span((0, 0), (0, 2))));
    let out = windows.press(PointerButton::Right, windows.at(1, 0), now);
    let copy = Action::CopySelection { session: SESSION, board: ClipboardTarget::Clipboard };
    let clear = Action::Select { session: SESSION, action: SelectAction::Clear };
    let at_copy = out.iter().position(|a| *a == copy);
    assert!(at_copy.is_some() && at_copy < out.iter().position(|a| *a == clear), "{out:?}");
    let mut mac = term();
    let out = mac.press(PointerButton::Middle, mac.at(1, 0), now);
    assert!(!out.iter().any(|a| matches!(a, Action::Paste { .. })));
    let mut copy_on_select = Settings::default();
    copy_on_select.terminal.copy_on_select = true;
    let mut term = term_with(&copy_on_select);
    let _press = term.press(PointerButton::Left, term.at(1, 0), now);
    let _drag = term.event(&UiEvent::PointerMoved(term.at(4, 0)));
    let out = term.release(PointerButton::Left, term.at(4, 0));
    assert!(
        out.contains(&Action::CopySelection {
            session: SESSION,
            board: ClipboardTarget::Clipboard
        })
    );
}
