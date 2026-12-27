//! The paste policy (`AC-SEC-01`, `docs/10` §3 item 2) and drops on a pane (`FR-UI-010`).

use super::*;
use crate::input::NamedKey;
use crate::overlay::PASTE_QUIET;
use crate::strings;
use crate::widgets::sidebar::SidebarRow;

/// `AC-SEC-01` (`docs/10` §3 item 2) and `docs/09` §5, §12 through the window.
#[test]
fn pastes_follow_the_policy() {
    let mut term = term();
    let mut out = Vec::new();
    term.view.paste(SESSION, "ls -la", &mut out);
    assert_eq!(inputs(&out), [b"ls -la".to_vec()]);
    out.clear();
    term.view.paste(SESSION, "one\ntwo", &mut out);
    assert_eq!(inputs(&out), Vec::<Vec<u8>>::new(), "asks first");
    let enter = UiEvent::Key(KeyEvent::press(Key::Named(NamedKey::Enter), Modifiers::NONE));
    term.wait(PASTE_QUIET);
    assert_eq!(inputs(&term.event(&enter)), [b"one\rtwo".to_vec()]);
    let mut bracketed =
        Term::new(&Settings::default(), Modes::BRACKETED_PASTE, ClipboardExtras::None);
    out.clear();
    bracketed.view.paste(SESSION, "a\x1b[201~b\nc", &mut out);
    assert_eq!(inputs(&out), [b"\x1b[200~ab\nc\x1b[201~".to_vec()], "no question, sanitized");
}

/// B-3, `docs/09` §12, through the window.
#[test]
#[cfg_attr(miri, ignore = "megabytes of text, 43 minutes; no unsafe code, runs in ci.yml")]
fn large_pastes_follow_the_policy() {
    let mut term = term();
    let mut out = Vec::new();
    let enter = UiEvent::Key(KeyEvent::press(Key::Named(NamedKey::Enter), Modifiers::NONE));
    // B-3, `docs/09` §12: over 1 MB asks with the size, up to the limit (3 MB by default).
    let large = "x".repeat(3_000_000);
    term.view.paste(SESSION, &large, &mut out);
    assert_eq!(inputs(&out), Vec::<Vec<u8>>::new(), "asks first");
    term.wait(PASTE_QUIET);
    assert_eq!(inputs(&term.event(&enter)), [large.into_bytes()]);
    out.clear();
    term.view.paste(SESSION, &"x".repeat(3_000_001), &mut out);
    assert_eq!(inputs(&out), Vec::<Vec<u8>>::new(), "refused");
    let notice = "Paste not sent: 3.0 MB is over the 3 MB limit (Settings, Terminal, paste limit).";
    assert_eq!(term.view.notice.as_deref(), Some(notice), "the size and the limit");
    let mut settings = Settings::default();
    settings.terminal.paste_limit_mb = ferrum_config::PasteLimitMb::new(1).unwrap();
    let mut small = term_with(&settings);
    small.view.paste(SESSION, &"x".repeat(1_000_001), &mut out);
    assert_eq!(inputs(&out), Vec::<Vec<u8>>::new());
    assert!(small.view.notice.as_deref().is_some_and(|n| n.contains("over the 1 MB limit")));
}

#[test]
fn files_dropped_on_a_pane_are_pasted_into_it() {
    let mut term = term();
    let mut out = Vec::new();
    let paths = [PathBuf::from("/a b")];
    term.view.drop_paths(&paths, Some(term.at(3, 3)), &mut out);
    assert_eq!(out, [Action::DropOnPane { session: SESSION, paths: paths.to_vec() }]);
}

/// Finding 9: the text confirmed is encoded for the modes of that moment and, like every paste,
/// comes back to the live screen.
#[test]
fn a_confirmed_paste_is_encoded_when_confirmed() {
    let mut term = term();
    let mut out = Vec::new();
    term.view.paste(SESSION, "one\ntwo", &mut out);
    let viewport = term.view.terminal().unwrap().grid_size().unwrap();
    term.view.apply(&snapshot(viewport, Modes::BRACKETED_PASTE), &mut out).unwrap();
    let _moved = term.event(&UiEvent::PointerMoved(term.at(3, 3)));
    let view = term.view.panes.view_mut(SESSION).unwrap();
    view.wheel(2, Point::new(0, 0), Modifiers::NONE, &mut out);
    term.wait(PASTE_QUIET);
    let out = term.event(&named(NamedKey::Enter));
    assert_eq!(inputs(&out), [b"\x1b[200~one\ntwo\x1b[201~".to_vec()]);
    assert!(out.contains(&Action::Scroll { session: SESSION, offset: 0 }), "{out:?}");
}

/// Finding 10: a dialog about a session goes with it, so its answer never reaches the session a
/// new daemon gives the same number.
#[test]
fn a_dialog_closes_with_its_session_or_the_connection() {
    let mut other = model();
    other.projects[0].sessions.retain(|session| session.id != SESSION);
    for gone in [Model::default(), other] {
        let mut term = term();
        term.view.paste(SESSION, "one\ntwo", &mut Vec::new());
        assert!(term.view.layers.overlay.is_some());
        term.view.set_model(model());
        assert!(term.view.layers.overlay.is_some(), "still there");
        term.view.set_model(gone);
        assert!(term.view.layers.overlay.is_none());
    }
}

/// Also under another question, which stays.
#[test]
fn a_covered_question_about_a_session_ends_with_the_connection() {
    let mut term = term();
    term.view.paste(SESSION, "one\ntwo", &mut Vec::new());
    term.view.ask_to_close(Some(1));
    term.view.disconnected();
    assert!(matches!(term.view.layers.overlay, Some(Overlay::CloseWindow(_))));
    let _cancelled = term.event(&named(NamedKey::Escape));
    assert!(term.view.layers.overlay.is_none());
}

/// Puts the user in something that has the keyboard.
type Enter = fn(&mut Term);

/// B2: the clipboard can come seconds after the paste key. A paste that asks takes the place of
/// nothing the user is in by then and says so; one that does not ask goes to its session.
#[test]
fn a_late_paste_replaces_nothing_the_user_is_in() {
    let busy: [(&str, Enter); 5] = [
        ("quick switch", |term| term.view.open_quick_switch()),
        ("menu", |term| term.view.open_menu(SidebarRow::Project(0), Point::new(5, 5))),
        ("rename", |term| {
            assert!(term.view.sidebar.start_rename(&model(), SidebarRow::Project(0), 20));
        }),
        ("search", |term| {
            term.view.set_protocol_minor(ferrum_proto::SEARCH_MINOR);
            term.view.open_search(&mut Vec::new());
            assert!(term.view.is_searching());
        }),
        ("picking", |term| {
            let _out = term.key("Y", Modifiers::CTRL.with(Modifiers::SHIFT));
            assert!(term.view.terminal().unwrap().picked_target().is_some());
        }),
    ];
    for (name, enter) in busy {
        let mut term = term();
        enter(&mut term);
        let state = |term: &Term| {
            let picked = term.view.terminal().unwrap().picked_target().map(str::to_owned);
            let renamed = term.view.sidebar.renaming().map(|(_, input)| input.text().to_owned());
            let overlay = term.view.layers.overlay.as_ref().map(std::mem::discriminant);
            (overlay, renamed, picked, term.view.is_searching())
        };
        let before = state(&term);
        let mut out = Vec::new();
        term.view.paste(SESSION, "one\ntwo", &mut out);
        assert_eq!(state(&term), before, "{name} goes on");
        assert_eq!(term.view.notice.as_deref(), Some(strings::PASTE_BUSY), "{name}");
        assert_eq!(out, [Action::Redraw], "{name}");
        term.view.paste(SESSION, "ls", &mut out);
        assert_eq!(inputs(&out), [b"ls".to_vec()], "{name}: to the session it was asked for");
        assert_eq!(state(&term), before, "{name}: not to a field");
    }
    // The question already open keeps its text.
    let mut term = term();
    term.view.paste(SESSION, "one\ntwo", &mut Vec::new());
    term.view.paste(SESSION, "three\nfour", &mut Vec::new());
    term.wait(PASTE_QUIET);
    assert_eq!(inputs(&term.event(&named(NamedKey::Enter))), [b"one\rtwo".to_vec()]);
}

/// B2: keys typed ahead of a paste's question do not confirm it, and the key that does is not
/// repeated into the program.
#[test]
fn keys_typed_ahead_do_not_confirm_a_paste() {
    let mut term = term();
    term.view.paste(SESSION, "one\ntwo", &mut Vec::new());
    term.wait(PASTE_QUIET / 2);
    assert_eq!(inputs(&term.event(&named(NamedKey::Enter))), Vec::<Vec<u8>>::new());
    term.wait(PASTE_QUIET);
    for text in ["l", "s"] {
        let _ignored = term.key(text, Modifiers::NONE);
    }
    assert_eq!(inputs(&term.event(&named(NamedKey::Enter))), Vec::<Vec<u8>>::new(), "ls, Enter");
    term.wait(PASTE_QUIET);
    let enter = KeyEvent::press(Key::Named(NamedKey::Enter), Modifiers::NONE);
    assert_eq!(inputs(&term.event(&UiEvent::Key(enter))), [b"one\rtwo".to_vec()]);
    let held = KeyEvent { state: KeyState::Repeated, ..enter };
    assert_eq!(inputs(&term.event(&UiEvent::Key(held))), Vec::<Vec<u8>>::new(), "still held");
}

/// A question that another one covered asks anew when it is given back: keys meant for the other
/// one answer nothing.
#[test]
fn a_question_given_back_waits_for_a_quiet_keyboard() {
    let mut term = term();
    term.view.paste(SESSION, "one\ntwo", &mut Vec::new());
    term.wait(PASTE_QUIET);
    term.view.ask_to_close(Some(1));
    let _cancelled = term.event(&named(NamedKey::Escape));
    assert_eq!(inputs(&term.event(&named(NamedKey::Enter))), Vec::<Vec<u8>>::new(), "too early");
    term.wait(PASTE_QUIET);
    assert_eq!(inputs(&term.event(&named(NamedKey::Enter))), [b"one\rtwo".to_vec()]);
}

/// B2: files dropped on the sidebar start a project, but not in place of a dialog.
#[test]
fn files_dropped_on_the_sidebar_replace_no_dialog() {
    let mut term = term();
    term.view.paste(SESSION, "one\ntwo", &mut Vec::new());
    let sidebar = Point::new(10, 400);
    term.view.drop_paths(&[PathBuf::from("/a")], Some(sidebar), &mut Vec::new());
    assert!(matches!(term.view.layers.overlay, Some(Overlay::Confirm(_))));
    let _closed = term.event(&named(NamedKey::Escape));
    term.view.drop_paths(&[PathBuf::from("/a")], Some(sidebar), &mut Vec::new());
    assert!(matches!(term.view.layers.overlay, Some(Overlay::NewProject(_))));
}
