//! Dialogs that open over others and give them back.

use std::path::PathBuf;

use ferrum_config::{Keybindings, Settings};
use ferrum_project::transfer::{TransferFailure, TransferOutcome};

use super::super::sidebar_tests::{key, model, named, typed, window};
use super::*;
use crate::action::{Action, Leaving};
use crate::edit::PickPurpose;
use crate::input::{Key, KeyEvent, Modifiers, NamedKey};

fn settings(view: &mut WindowView) {
    view.open_settings(&Settings::default(), &Keybindings::default(), &mut Vec::new());
}

fn name_typed(view: &mut WindowView) -> Option<String> {
    view.ime_input().map(|input| input.text().to_owned())
}

/// The question of *Quit*, and the settings, open over a dialog and give it back.
#[test]
fn a_dialog_comes_back_when_what_covered_it_closes() {
    let mut view = window(model());
    view.open_new_project();
    typed(&mut view, "Shop");
    view.ask_to_close(Some(1));
    view.ask_to_close(Some(2)); // the question again, not two of them
    settings(&mut view);
    settings(&mut view);
    assert!(matches!(view.layers.overlay, Some(Overlay::Settings(_))));
    view.ask_to_close(Some(2));
    settings(&mut view); // open under the question: on top again
    assert_eq!(view.overlays().count(), 3);
    let escape = |view: &mut WindowView| {
        view.layers.repaint_all = false;
        let _closed = named(view, NamedKey::Escape, Modifiers::NONE);
        assert!(view.layers.repaint_all);
    };
    escape(&mut view);
    assert!(matches!(view.layers.overlay, Some(Overlay::CloseWindow(_))));
    // Escape held down closes no more.
    let held = KeyEvent::press(Key::Named(NamedKey::Escape), Modifiers::NONE);
    let _held = key(&mut view, KeyEvent { state: crate::input::KeyState::Repeated, ..held });
    assert!(matches!(view.layers.overlay, Some(Overlay::CloseWindow(_))));
    escape(&mut view);
    assert_eq!(name_typed(&mut view).as_deref(), Some("Shop"));
    escape(&mut view);
    assert!(view.layers.overlay.is_none());
}

/// A menu or the palette is not worth coming back to.
#[test]
fn a_menu_goes_away_under_a_question() {
    let mut view = window(model());
    view.open_palette();
    view.ask_to_close(None);
    let answer = named(&mut view, NamedKey::Enter, Modifiers::NONE);
    assert!(answer.contains(&Action::Leave(Leaving::KeepSessions)), "{answer:?}");
    assert!(view.layers.overlay.is_none());
}

/// What a covered dialog waits for finds it: the folders picked, the end of an export.
#[test]
fn an_answer_finds_a_covered_dialog() {
    let mut view = window(model());
    let mut out = Vec::new();
    view.open_export();
    view.ask_to_close(Some(1));
    view.transfer_finished(&TransferOutcome::Failed(TransferFailure::DiskFull), &mut out);
    assert_eq!((view.overlays().count(), view.notice.take()), (2, None), "the dialog tells it");
    view.transfer_finished(&TransferOutcome::Exported { files: 3 }, &mut out);
    assert_eq!(view.overlays().count(), 1, "it is done");
    assert!(matches!(view.layers.overlay, Some(Overlay::CloseWindow(_))));
    assert!(view.notice.is_some());

    let mut view = window(model());
    view.open_export();
    let purpose = PickPurpose::ExportFolder(view.ime_input().unwrap().id());
    view.ask_to_close(Some(1));
    view.folders_picked(purpose, &[PathBuf::from("/w/shop")], &mut out);
    let _cancelled = named(&mut view, NamedKey::Escape, Modifiers::NONE);
    let path = name_typed(&mut view).unwrap();
    assert!(path.contains("shop"), "{path}");
}
