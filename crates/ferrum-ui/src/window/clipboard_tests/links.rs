//! Links under the pointer (`FR-TERM-016`).

use super::*;

/// `FR-TERM-016`, `docs/09` §5, `docs/10` §3 item 6: hovering shows the target in the status
/// bar; Ctrl+click opens a found URL or an OSC 8 link; a plain click selects.
#[test]
fn links_show_on_hover_and_open_on_ctrl_click() {
    let mut term = term();
    let _hover = term.event(&UiEvent::PointerMoved(term.at(8, 0)));
    let message = clipboard::status_message(&term.view.panes, (None, term.view.pointer), None);
    assert_eq!(message, Some("https://example.test/x"));
    let _ctrl = term.event(&UiEvent::Modifiers(Modifiers::CTRL));
    let out = term.press(PointerButton::Left, term.at(8, 0), Instant::now());
    let link = Link::Url("https://example.test/x".into());
    assert!(out.contains(&Action::OpenLink { session: SESSION, link }));
    assert_eq!(selects(&out), [], "a link click does not select");
    let _up = term.release(PointerButton::Left, term.at(8, 0));
    let out = term.press(PointerButton::Left, term.at(1, 1), Instant::now());
    assert!(out.contains(&Action::OpenLink { session: SESSION, link: Link::Url(OSC8.into()) }));
    let _up = term.release(PointerButton::Left, term.at(1, 1));
    let _none = term.event(&UiEvent::Modifiers(Modifiers::NONE));
    let out = term.press(PointerButton::Left, term.at(8, 0), Instant::now());
    assert_eq!(selects(&out).len(), 1);
}

/// Finding 6: Ctrl+click opens a link even in a program that tracks the mouse; off a link the
/// program gets the click.
#[test]
fn ctrl_click_opens_a_link_in_a_program_tracking_the_mouse() {
    let mut term = Term::new(&Settings::default(), Modes::MOUSE_NORMAL, ClipboardExtras::None);
    let _ctrl = term.event(&UiEvent::Modifiers(Modifiers::CTRL));
    let out = term.press(PointerButton::Left, term.at(8, 0), Instant::now());
    assert!(out.iter().any(|a| matches!(a, Action::OpenLink { .. })), "{out:?}");
    assert_eq!(inputs(&out), Vec::<Vec<u8>>::new());
    assert_eq!(inputs(&term.release(PointerButton::Left, term.at(8, 0))), Vec::<Vec<u8>>::new());
    let out = term.press(PointerButton::Left, term.at(1, 0), Instant::now());
    assert_eq!(inputs(&out).len(), 1, "no link there: reported");
}

/// Finding 7: a notice shows over the hovered link until the next key or click.
#[test]
fn a_notice_wins_over_the_hovered_link() {
    let mut term = term();
    let _hover = term.event(&UiEvent::PointerMoved(term.at(8, 0)));
    let shown =
        clipboard::status_message(&term.view.panes, (None, term.view.pointer), Some("notice"));
    assert_eq!(shown, Some("notice"));
}

/// Finding 14: the status bar goes back when the pointer leaves the link for anywhere else.
#[test]
fn leaving_a_link_asks_for_a_repaint() {
    let mut term = term();
    let status = term.view.layout().status;
    let edge = term.view.layout().terminal.right() - 1;
    let places = [
        UiEvent::PointerLeft,
        UiEvent::PointerMoved(Point::new(status.x + 40, status.y + 5)),
        UiEvent::PointerMoved(Point::new(edge, status.y - 60)),
    ];
    for (index, away) in places.iter().enumerate() {
        let _hover = term.event(&UiEvent::PointerMoved(term.at(8, 0)));
        assert!(term.view.terminal().unwrap().hovered_target().is_some());
        let out = term.event(away);
        assert!(out.contains(&Action::Redraw), "place {index}: {out:?}");
        assert_eq!(term.view.terminal().unwrap().hovered_target(), None, "place {index}");
    }
}
