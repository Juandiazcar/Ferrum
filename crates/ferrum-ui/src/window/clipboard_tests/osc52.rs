//! OSC 52 requests by policy (`AC-SEC-01`, `docs/10` §3 item 4).

use super::*;
use crate::input::NamedKey;
use crate::overlay::READ_QUIET;
use crate::widgets::sidebar::SidebarRow;

/// `AC-SEC-01` (`docs/10` §3 item 4): writes allowed with a notice unless denied; reads only
/// under `ask`, once the user allows.
#[test]
fn osc_52_follows_the_policy() {
    let store =
        ClipboardRequest::Store { target: ClipboardTarget::Clipboard, text: Text::new("x") };
    let load = ClipboardRequest::Load { request: 7, target: ClipboardTarget::Clipboard };
    let mut term = term();
    let mut out = Vec::new();
    term.view.clipboard_request(SESSION, &store, &mut out);
    let write = Action::WriteClipboard { board: ClipboardTarget::Clipboard, text: "x".into() };
    assert!(out.contains(&write));
    assert_eq!(term.view.notice.as_deref(), Some("backend set the clipboard."));
    out.clear();
    term.view.clipboard_request(SESSION, &load, &mut out);
    assert!(term.view.layers.overlay.is_none(), "write-only: reads are denied");
    let mut deny = Settings::default();
    deny.terminal.osc52 = Osc52Policy::Deny;
    let mut denied = term_with(&deny);
    out.clear();
    denied.view.clipboard_request(SESSION, &store, &mut out);
    assert!(!out.iter().any(|a| matches!(a, Action::WriteClipboard { .. })));
    let mut ask = Settings::default();
    ask.terminal.osc52 = Osc52Policy::Ask;
    let mut asking = term_with(&ask);
    asking.view.clipboard_request(SESSION, &load, &mut out);
    assert!(asking.view.layers.overlay.is_some(), "asks");
    let enter = |term: &mut Term| term.event(&named(NamedKey::Enter));
    asking.wait(READ_QUIET);
    let out = enter(&mut asking);
    assert!(!out.contains(&answer(ClipboardTarget::Clipboard)), "Cancel has the keyboard");
    assert!(asking.view.layers.overlay.is_none(), "denied");
    asking.view.clipboard_request(SESSION, &load, &mut Vec::new());
    asking.wait(READ_QUIET);
    let _tab = asking.event(&named(NamedKey::Tab));
    assert!(enter(&mut asking).contains(&answer(ClipboardTarget::Clipboard)));
}

fn answer(board: ClipboardTarget) -> Action {
    Action::AnswerClipboardRead { session: SESSION, board, request: 7 }
}

fn asking(extras: ClipboardExtras) -> Term {
    let mut ask = Settings::default();
    ask.terminal.osc52 = Osc52Policy::Ask;
    Term::new(&ask, Modes::default(), extras)
}

/// The dialog answers the read that is waiting: the daemon keeps the latest one of a clipboard, so
/// a second read of the same one gives the dialog its number. A read of another session or of
/// another clipboard stays denied and changes nothing.
#[test]
fn the_read_dialog_answers_the_latest_read_of_its_clipboard() {
    let mut term = asking(ClipboardExtras::Primary);
    let load = |request, target| ClipboardRequest::Load { request, target };
    let board = ClipboardTarget::Clipboard;
    let reads = [(SESSION, 7, board), (SESSION, 8, board), (SESSION, 9, ClipboardTarget::Primary)];
    for (session, request, target) in reads.into_iter().chain([(SessionId(2), 10, board)]) {
        term.view.clipboard_request(session, &load(request, target), &mut Vec::new());
    }
    term.wait(READ_QUIET);
    let _tab = term.event(&named(NamedKey::Tab));
    let out = term.event(&named(NamedKey::Enter));
    let answers: Vec<_> =
        out.iter().filter(|a| matches!(a, Action::AnswerClipboardRead { .. })).collect();
    assert_eq!(answers, [&Action::AnswerClipboardRead { session: SESSION, board, request: 8 }]);
    assert!(term.view.layers.overlay.is_none(), "one question at a time");
}

/// Finding 2: a key already held when the program's dialog opens does nothing in it.
#[test]
fn a_held_key_does_not_answer_the_read_dialog() {
    let mut term = asking(ClipboardExtras::None);
    let load = ClipboardRequest::Load { request: 7, target: ClipboardTarget::Clipboard };
    term.view.clipboard_request(SESSION, &load, &mut Vec::new());
    for key in [NamedKey::Tab, NamedKey::Enter] {
        let held = KeyEvent {
            state: KeyState::Repeated,
            ..KeyEvent::press(Key::Named(key), Modifiers::NONE)
        };
        let out = term.event(&UiEvent::Key(held));
        assert!(!out.contains(&answer(ClipboardTarget::Clipboard)));
        assert!(term.view.layers.overlay.is_some(), "{key:?}: still asking");
    }
}

const LOAD: ClipboardRequest =
    ClipboardRequest::Load { request: 7, target: ClipboardTarget::Clipboard };

/// B1 (`docs/10` §3 item 4): keys on their way to the shell (`s<Tab><Enter>`, a completion) allow
/// nothing and reach nothing. Once the keyboard was quiet, text denies: the user is typing.
#[test]
#[cfg_attr(
    miri,
    ignore = "keys come within the quiet time of the real clock, and Miri takes seconds for each"
)]
fn keys_typed_ahead_do_not_allow_a_read() {
    let mut term = asking(ClipboardExtras::None);
    term.view.clipboard_request(SESSION, &LOAD, &mut Vec::new());
    let almost = READ_QUIET.mul_f32(0.9);
    for _ in 0..2 {
        for event in [
            UiEvent::Key(KeyEvent::typed("s", Modifiers::NONE)),
            named(NamedKey::Tab),
            named(NamedKey::Enter),
            UiEvent::Commit("é"),
        ] {
            let out = term.event(&event);
            assert_eq!((inputs(&out), out.contains(&LOAD_ANSWER)), (vec![], false), "{event:?}");
            term.wait(almost); // each key starts the quiet time again
        }
    }
    assert!(term.view.layers.overlay.is_some(), "still asking");
    term.wait(READ_QUIET);
    let s = KeyEvent::typed("s", Modifiers::NONE);
    let out = term.event(&UiEvent::Key(s));
    assert_eq!((inputs(&out), out.contains(&LOAD_ANSWER)), (vec![], false));
    assert!(term.view.layers.overlay.is_none(), "denied");
    let held = KeyEvent { state: KeyState::Repeated, ..s };
    assert_eq!(inputs(&term.event(&UiEvent::Key(held))), Vec::<Vec<u8>>::new(), "the same key");
    assert_eq!(inputs(&term.key("s", Modifiers::NONE)), [b"s".to_vec()], "the next one");
    // Text of an input method denies as well; the composition before it does not reach the shell.
    term.view.clipboard_request(SESSION, &LOAD, &mut Vec::new());
    term.wait(READ_QUIET);
    assert_eq!(inputs(&term.event(&UiEvent::Preedit("e"))), Vec::<Vec<u8>>::new());
    assert_eq!(term.view.terminal().unwrap().preedit, "");
    assert_eq!(inputs(&term.event(&UiEvent::Commit("é"))), Vec::<Vec<u8>>::new());
    assert!(term.view.layers.overlay.is_none(), "denied");
}

const LOAD_ANSWER: Action =
    Action::AnswerClipboardRead { session: SESSION, board: ClipboardTarget::Clipboard, request: 7 };

/// B1: `Esc` denies at once, and a newer read starts the quiet time again.
#[test]
fn escape_denies_at_once_and_a_newer_read_asks_anew() {
    let mut term = asking(ClipboardExtras::None);
    term.view.clipboard_request(SESSION, &LOAD, &mut Vec::new());
    let _denied = term.event(&named(NamedKey::Escape));
    assert!(term.view.layers.overlay.is_none());
    term.view.clipboard_request(SESSION, &LOAD, &mut Vec::new());
    term.wait(READ_QUIET);
    let _tab = term.event(&named(NamedKey::Tab));
    term.view.clipboard_request(SESSION, &LOAD, &mut Vec::new());
    assert!(!term.event(&named(NamedKey::Enter)).contains(&LOAD_ANSWER), "another request");
    term.wait(READ_QUIET);
    assert!(term.event(&named(NamedKey::Enter)).contains(&LOAD_ANSWER));
}

/// Finding 2: the program's question never takes the place of what the user is using; the read
/// stays denied.
#[test]
fn the_read_dialog_replaces_no_overlay_and_no_rename() {
    let load = ClipboardRequest::Load { request: 7, target: ClipboardTarget::Clipboard };
    let mut term = asking(ClipboardExtras::None);
    term.view.open_quick_switch();
    term.view.clipboard_request(SESSION, &load, &mut Vec::new());
    assert!(matches!(term.view.layers.overlay, Some(Overlay::QuickSwitch(_))));
    let mut term = asking(ClipboardExtras::None);
    assert!(term.view.sidebar.start_rename(&model(), SidebarRow::Project(0), 20));
    term.view.clipboard_request(SESSION, &load, &mut Vec::new());
    assert!(term.view.layers.overlay.is_none(), "the rename goes on");
    let mut term = asking(ClipboardExtras::None);
    let _picked = term.key("Y", Modifiers::CTRL.with(Modifiers::SHIFT));
    term.view.clipboard_request(SESSION, &load, &mut Vec::new());
    assert!(term.view.layers.overlay.is_none(), "the picking goes on");
}

/// Finding 24 (`docs/11` §5): the primary selection is Linux's; elsewhere a write to it is
/// ignored and a read is answered (empty: there is no such clipboard) without a question.
#[test]
fn the_primary_selection_is_ignored_where_there_is_none() {
    let target = ClipboardTarget::Primary;
    let store = ClipboardRequest::Store { target, text: Text::new("x") };
    let load = ClipboardRequest::Load { request: 7, target };
    for extras in [ClipboardExtras::None, ClipboardExtras::RightClick] {
        let mut term = asking(extras);
        let mut out = Vec::new();
        term.view.clipboard_request(SESSION, &store, &mut out);
        assert_eq!((out.as_slice(), term.view.notice.as_deref()), (&[][..], None));
        term.view.clipboard_request(SESSION, &load, &mut out);
        assert_eq!(out, [answer(target)]);
        assert!(term.view.layers.overlay.is_none(), "no question");
    }
    let mut linux = asking(ClipboardExtras::Primary);
    let mut out = Vec::new();
    linux.view.clipboard_request(SESSION, &store, &mut out);
    assert!(out.iter().any(|a| matches!(a, Action::WriteClipboard { .. })));
}
