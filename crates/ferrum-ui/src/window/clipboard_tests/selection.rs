//! Selecting with the mouse (`FR-TERM-014`).

use super::*;

/// `FR-TERM-014`: drag, double-click (word), triple-click (line), Alt+drag (rectangle),
/// Shift+click (extend); a plain click clears.
#[test]
fn the_mouse_selects_by_cells_words_lines_and_rectangles() {
    let mut term = term();
    let now = Instant::now();
    let out = term.press(PointerButton::Left, term.at(1, 0), now);
    let start = SelectAction::Start { point: stable(0, 1), kind: SelectionKind::Simple };
    assert_eq!(selects(&out), [start]);
    let out = term.event(&UiEvent::PointerMoved(term.at(5, 1)));
    assert_eq!(selects(&out), [SelectAction::Extend(stable(1, 5))]);
    let out = term.release(PointerButton::Left, term.at(5, 1));
    assert_eq!(selects(&out), []);
    // A second and a third quick click on the same cell: word, then line.
    let _first = term.press(PointerButton::Left, term.at(5, 0), now);
    let _up = term.release(PointerButton::Left, term.at(5, 0));
    let out = term.press(PointerButton::Left, term.at(5, 0), now + Duration::from_millis(50));
    assert_eq!(
        selects(&out),
        [SelectAction::Start { point: stable(0, 5), kind: SelectionKind::Word }]
    );
    let _up = term.release(PointerButton::Left, term.at(5, 0));
    let out = term.press(PointerButton::Left, term.at(5, 0), now + Duration::from_millis(100));
    assert_eq!(
        selects(&out),
        [SelectAction::Start { point: stable(0, 5), kind: SelectionKind::Line }]
    );
    let out = term.release(PointerButton::Left, term.at(5, 0));
    assert_eq!(selects(&out), [], "a triple-click is a selection, not a clear");
    // Alt: a rectangle; a click that does not move clears it.
    let _alt = term.event(&UiEvent::Modifiers(Modifiers::ALT));
    let later = now + Duration::from_secs(5);
    let out = term.press(PointerButton::Left, term.at(2, 1), later);
    assert_eq!(
        selects(&out),
        [SelectAction::Start { point: stable(1, 2), kind: SelectionKind::Block }]
    );
    let out = term.release(PointerButton::Left, term.at(2, 1));
    assert_eq!(selects(&out), [SelectAction::Clear]);
    // Shift+click extends the selection the daemon shows.
    let _none = term.event(&UiEvent::Modifiers(Modifiers::SHIFT));
    term.select_daemon(Some(span((0, 1), (0, 3))));
    let out = term.press(PointerButton::Left, term.at(7, 1), later + Duration::from_secs(5));
    assert_eq!(selects(&out), [SelectAction::Extend(stable(1, 7))]);
}

#[test]
fn a_program_tracking_the_mouse_gets_the_clicks_unless_shift_is_held() {
    let mut term = Term::new(&Settings::default(), Modes::MOUSE_NORMAL, ClipboardExtras::None);
    let out = term.press(PointerButton::Left, term.at(1, 0), Instant::now());
    assert_eq!(selects(&out), []);
    assert!(out.iter().any(|a| matches!(a, Action::Input { .. })), "reported: {out:?}");
    let out = term.release(PointerButton::Left, term.at(1, 0));
    assert!(out.iter().any(|a| matches!(a, Action::Input { .. })), "release reported");
    let _shift = term.event(&UiEvent::Modifiers(Modifiers::SHIFT));
    let out = term.press(PointerButton::Left, term.at(1, 0), Instant::now());
    assert_eq!(selects(&out).len(), 1, "Shift selects");
    assert!(!out.iter().any(|a| matches!(a, Action::Input { .. })));
}

/// `FR-TERM-014` auto-scroll: a drag past the bottom asks for one wake-up at a time, each step
/// scrolls a line and extends; none once the drag ends.
#[test]
fn dragging_past_an_edge_auto_scrolls_only_while_the_drag_lasts() {
    let mut term = term();
    let _press = term.press(PointerButton::Left, term.at(1, 1), Instant::now());
    let _scrolled_up = term.event(&UiEvent::Wheel(WheelDelta::Lines(1.0)));
    let below = Point::new(term.at(3, 0).x, SIZE.1 - 30);
    let pace = Duration::from_millis(50);
    let out = term.event(&UiEvent::PointerMoved(below));
    assert_eq!(out.iter().filter(|a| **a == Action::AutoScroll(pace)).count(), 1);
    let again = term.event(&UiEvent::PointerMoved(Point::new(below.x + 1, below.y)));
    assert!(!again.contains(&Action::AutoScroll(pace)), "one wake-up at a time");
    let mut out = Vec::new();
    term.view.auto_scroll(&mut out);
    assert!(out.contains(&Action::AutoScroll(pace)), "still past the edge: {out:?}");
    assert!(out.iter().any(|a| matches!(a, Action::Scroll { .. })));
    assert!(matches!(selects(&out).last(), Some(SelectAction::Extend(_))));
    let _up = term.release(PointerButton::Left, below);
    let mut out = Vec::new();
    term.view.auto_scroll(&mut out);
    assert_eq!(out, [], "no step after the drag");
}

/// Finding 26: another button going down or up during the drag neither ends it nor acts.
#[test]
fn only_the_left_button_ends_a_selection_drag() {
    let mut term = Term::new(&Settings::default(), Modes::default(), ClipboardExtras::Primary);
    let _press = term.press(PointerButton::Left, term.at(1, 0), Instant::now());
    let _drag = term.event(&UiEvent::PointerMoved(term.at(4, 0)));
    for button in [PointerButton::Right, PointerButton::Middle] {
        let out = term.press(button, term.at(4, 0), Instant::now());
        assert!(!out.iter().any(|a| matches!(a, Action::Paste { .. })), "{out:?}");
        let out = term.release(button, term.at(4, 0));
        assert!(!out.iter().any(|a| matches!(a, Action::CopySelection { .. })), "{out:?}");
    }
    let out = term.event(&UiEvent::PointerMoved(term.at(6, 0)));
    assert_eq!(selects(&out), [SelectAction::Extend(stable(0, 6))], "the drag goes on");
    let out = term.release(PointerButton::Left, term.at(6, 0));
    assert!(out.iter().any(|a| matches!(a, Action::CopySelection { .. })));
}

/// Finding 27 (`AC-PERF-06`): with nothing left to scroll the wake-ups end.
#[test]
fn auto_scroll_stops_where_the_history_ends() {
    let mut alternate = Term::new(&Settings::default(), Modes::ALT_SCREEN, ClipboardExtras::None);
    let mut live = term();
    for (term, y) in [(&mut alternate, 0), (&mut live, SIZE.1 - 30)] {
        let _press = term.press(PointerButton::Left, term.at(1, 1), Instant::now());
        let edge = Point::new(term.at(3, 0).x, y);
        let _drag = term.event(&UiEvent::PointerMoved(edge));
        let mut out = Vec::new();
        term.view.auto_scroll(&mut out);
        assert_eq!(out, [], "nothing moved: no other wake-up");
    }
}
