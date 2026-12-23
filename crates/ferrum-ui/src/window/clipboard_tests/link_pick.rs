//! *Open link* (`FR-TERM-016`, maintainer decision Q-54): a link picked and opened by keyboard.

use super::*;
use crate::input::NamedKey;

/// What ends a picking.
type End = fn(&mut Term);

const URL: &str = "https://example.test/x";

fn pick(term: &mut Term) -> Vec<Action> {
    term.key("Y", Modifiers::CTRL.with(Modifiers::SHIFT))
}

/// What the status bar shows.
fn status(term: &Term) -> Option<&str> {
    let from = (term.view.model.focused, term.view.pointer);
    clipboard::status_message(&term.view.panes, from, term.view.notice.as_deref())
}

fn opened(out: &[Action]) -> Vec<&Link> {
    out.iter()
        .filter_map(|a| if let Action::OpenLink { link, .. } = a { Some(link) } else { None })
        .collect()
}

/// Row `y` of the screen becomes `text`; `true` when a frame is needed.
fn output(term: &mut Term, y: u16, text: &str, has_more: bool) -> bool {
    let viewport = term.view.terminal().unwrap().grid_size().unwrap();
    let DaemonMessage::Snapshot(shown) = snapshot(viewport, Modes::default()) else { panic!() };
    let mut rows = RowBlock::new();
    if !text.is_empty() {
        let chars: Vec<String> = text.chars().map(String::from).collect();
        let cells = chars.iter().map(|text| CellRef {
            text,
            width: CellWidth::Single,
            style: Style::default(),
        });
        rows.push_row(y, viewport.cols, cells).unwrap();
    }
    let damage = ferrum_proto::Damage {
        session_id: SESSION,
        rows,
        cursor: shown.cursor,
        scroll_delta: 0,
        modes: None,
        has_more,
    };
    term.view.apply(&DaemonMessage::Damage(damage), &mut Vec::new()).unwrap()
}

#[test]
fn picking_goes_from_the_last_link_to_the_first_and_around() {
    let mut term = term();
    let _rows = output(&mut term, 3, "(https://a.test/1), src/main.rs:7 12:30:45 end", false);
    let expected = ["src/main.rs:7", "https://a.test/1", OSC8, URL, "src/main.rs:7"];
    for target in expected {
        assert!(pick(&mut term).contains(&Action::Redraw));
        assert_eq!(status(&term), Some(target));
    }
}

#[test]
fn enter_opens_the_picked_link_and_never_reaches_the_program() {
    let mut term = term();
    let _picked = pick(&mut term);
    let enter = KeyEvent::press(Key::Named(NamedKey::Enter), Modifiers::NONE);
    let out = term.event(&UiEvent::Key(enter));
    assert_eq!(opened(&out), [&Link::Url(OSC8.into())]);
    let held = KeyEvent { state: KeyState::Repeated, ..enter };
    for event in [&out, &term.event(&UiEvent::Key(held))] {
        assert_eq!(inputs(event), Vec::<Vec<u8>>::new());
    }
    assert_eq!(status(&term), None, "the picking ended");
    assert_eq!(inputs(&term.event(&named(NamedKey::Enter))), [b"\r".to_vec()], "a new Enter");
}

#[test]
fn escape_cancels_and_any_other_key_ends_it_and_goes_on() {
    let mut term = term();
    let _picked = pick(&mut term);
    let out = term.event(&named(NamedKey::Escape));
    assert!(out.contains(&Action::Redraw));
    assert_eq!((inputs(&out), opened(&out)), (vec![], vec![]));
    assert_eq!(status(&term), None);
    let _picked = pick(&mut term);
    assert_eq!(inputs(&term.key("a", Modifiers::NONE)), [b"a".to_vec()]);
    assert_eq!(status(&term), None);
    // The modifiers of the next *Open link* go down first: they keep the pick.
    let _picked = pick(&mut term);
    let _shift = term.event(&named(NamedKey::Shift));
    let _again = pick(&mut term);
    assert_eq!(status(&term), Some(URL));
}

#[test]
fn a_click_the_focus_an_overlay_or_new_rows_end_the_picking() {
    let ends: [(&str, End); 6] = [
        ("click", |term| {
            let _out = term.press(PointerButton::Left, term.at(30, 5), Instant::now());
        }),
        ("window focus", |term| {
            let _out = term.event(&UiEvent::Focus(WindowFocus::Unfocused));
        }),
        ("overlay", |term| term.view.open_quick_switch()),
        ("typed by the input method", |term| {
            let _out = term.event(&UiEvent::Commit("x"));
        }),
        ("rows", |term| {
            let _out = output(term, 5, "new", false);
        }),
        ("a new snapshot", |term| {
            let viewport = term.view.terminal().unwrap().grid_size().unwrap();
            term.view.apply(&snapshot(viewport, Modes::default()), &mut Vec::new()).unwrap();
        }),
    ];
    for (name, end) in ends {
        let mut term = term();
        let _picked = pick(&mut term);
        assert!(status(&term).is_some(), "{name}");
        end(&mut term);
        assert_eq!(term.view.terminal().unwrap().picked_target(), None, "{name}");
    }
    let mut term = term();
    let _picked = pick(&mut term);
    let _cursor = output(&mut term, 0, "", false);
    assert_eq!(status(&term), Some(OSC8), "only the cursor moved");
}

/// Finding 21 holds: rows that end the picking repaint when their frame is whole.
#[test]
fn a_partial_frame_ends_the_picking_without_a_repaint() {
    let mut term = term();
    let _picked = pick(&mut term);
    assert!(!output(&mut term, 5, "new", true));
    assert!(output(&mut term, 6, "end", false));
}

#[test]
fn with_no_link_a_notice_says_so_and_keys_stay_the_programs() {
    let mut term = term();
    for y in [0, 1] {
        let _plain = output(&mut term, y, "plain", false);
    }
    assert!(pick(&mut term).contains(&Action::Redraw));
    assert_eq!(status(&term), Some(crate::strings::NO_LINK));
    assert_eq!(inputs(&term.event(&named(NamedKey::Enter))), [b"\r".to_vec()]);
}

#[test]
fn the_shortcut_can_be_rebound() {
    let mut user = Keybindings::default();
    let name = ferrum_config::ActionName::try_from("open_link".to_owned()).unwrap();
    let chord = ferrum_config::Chord::parse("Ctrl+Shift+U");
    user.bindings = vec![ferrum_config::Binding::new(name, chord)];
    let mut term = term();
    term.view.keymap = Keymap::new(Platform::Other, &user);
    let _old = pick(&mut term);
    assert_eq!(status(&term), None);
    let _new = term.key("U", Modifiers::CTRL.with(Modifiers::SHIFT));
    assert_eq!(status(&term), Some(OSC8));
}
