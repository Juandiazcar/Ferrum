//! The items of the menu bar on what has the keyboard.

use super::super::sidebar_tests::{model, typed, window};
use super::*;
use crate::action::Command;

fn did(view: &mut WindowView, edit: Edit) -> Vec<Action> {
    let mut out = Vec::new();
    view.edit(edit, &mut out);
    out
}

fn can(view: &mut WindowView) -> [bool; 3] {
    [Edit::Copy, Edit::Paste, Edit::SelectAll].map(|edit| view.can_edit(edit))
}

/// *Select All* used to type an `a` into the program.
#[test]
fn a_pane_has_no_text_to_select_and_gets_no_key() {
    let mut view = window(model());
    assert_eq!(can(&mut view), [false, true, false], "nothing is selected");
    for edit in [Edit::Copy, Edit::SelectAll] {
        assert_eq!(did(&mut view, edit), [], "{edit:?}");
    }
    let paste = did(&mut view, Edit::Paste);
    assert!(matches!(paste[..], [Action::Paste { .. }]), "{paste:?}");
}

/// Clicked in pass-through they act as ever: a click is not a key.
#[test]
fn pass_through_takes_the_keys_and_not_the_items() {
    let mut view = window(model());
    assert!(!view.takes_every_key());
    view.command(Command::PassThrough, &mut Vec::new());
    assert!(view.takes_every_key());
    assert!(matches!(did(&mut view, Edit::Paste)[..], [Action::Paste { .. }]));
    assert_eq!(did(&mut view, Edit::SelectAll), []);
    // A dialog has the keyboard, so no program does.
    view.ask_to_close(Some(1));
    assert!(!view.takes_every_key());
    assert_eq!(can(&mut view), [false; 3], "a question has no text");
    assert_eq!(did(&mut view, Edit::Paste), [], "nor the pane under it the keyboard");
}

#[test]
fn the_items_edit_the_text_input_with_the_keyboard() {
    let mut view = window(model());
    view.open_new_project();
    typed(&mut view, "Shop");
    assert_eq!(can(&mut view), [false, true, true]);
    let _selected = did(&mut view, Edit::SelectAll);
    assert_eq!(can(&mut view), [true; 3]);
    let copied = did(&mut view, Edit::Copy);
    assert!(
        copied.iter().any(|a| matches!(a, Action::CopyText(text) if text == "Shop")),
        "{copied:?}"
    );
    let pasted = did(&mut view, Edit::Paste);
    assert!(pasted.iter().any(|action| matches!(action, Action::PasteText(_))), "{pasted:?}");
}
