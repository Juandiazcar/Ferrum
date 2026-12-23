//! Copy, cut and paste in every text input (`docs/02` §7, finding 3).

use super::*;
use crate::model::ProjectEntry;
use crate::overlay::{AddDirectory, Picker};
use crate::widgets::sidebar::SidebarRow;

/// Opens a text input.
type Open = fn(&mut WindowView, &ProjectEntry);

/// The text of the input with the keyboard.
fn input_text(term: &mut Term) -> String {
    term.view.ime_input().unwrap().text().to_owned()
}

#[test]
fn every_text_input_copies_cuts_and_pastes_one_line() {
    let project = model().projects[0].clone();
    let open: [(&str, Open); 5] = [
        ("rename", |view, _| {
            assert!(view.sidebar.start_rename(&model(), SidebarRow::Project(0), 64));
        }),
        ("quick switch", |view, _| view.open_quick_switch()),
        ("new project", |view, _| view.open_new_project()),
        ("add directory", |view, project| {
            view.open(Overlay::AddDirectory(Box::new(AddDirectory::new(
                project.id,
                project.roots.clone(),
            ))));
        }),
        ("picker", |view, project| {
            view.open(Overlay::Picker(Box::new(Picker::new(project, Point::new(0, 0)))));
            view.ime_input().unwrap().paste("i");
        }),
    ];
    for (name, open) in open {
        let mut term = term();
        open(&mut term.view, &project);
        let _all = term.key("a", Modifiers::CTRL);
        let asked = term.view.ime_input().unwrap().id();
        assert!(term.key("v", Modifiers::CTRL).contains(&Action::PasteText(asked)), "{name}");
        // A line break and an escape sequence do not reach the field.
        let text = if name == "picker" { "\u{1b}" } else { "/a\n\u{1b}b" };
        let mut out = Vec::new();
        term.view.paste_text(asked, text, &mut out);
        assert!(out.contains(&Action::Redraw), "{name}");
        let pasted = input_text(&mut term);
        assert!(!pasted.chars().any(char::is_control), "{name}: {pasted:?}");
        if name != "picker" {
            assert_eq!(pasted, "/a  b", "{name}");
        }
        let _all = term.key("a", Modifiers::CTRL);
        assert!(
            term.key("c", Modifiers::CTRL).contains(&Action::CopyText(pasted.clone())),
            "{name}"
        );
        assert!(term.key("x", Modifiers::CTRL).contains(&Action::CopyText(pasted)), "{name}");
        assert_eq!(input_text(&mut term), "", "{name}: cut");
    }
}

/// A paste does what typing does in its field, and one that arrives after the field went is
/// dropped.
#[test]
fn a_paste_counts_as_typing_and_needs_a_field() {
    let mut term = term();
    term.view.open_new_project();
    let asked = term.view.ime_input().unwrap().id();
    term.view.paste_text(asked, "mine", &mut Vec::new());
    let paths = [PathBuf::from("/w/other")];
    let _open = term.view.with_overlay(&mut Vec::new(), |overlay, ctx| {
        if let Overlay::NewProject(dialog) = overlay {
            dialog.add_paths(&paths, ctx);
        }
        crate::overlay::Reply::Keep
    });
    assert_eq!(input_text(&mut term), "mine", "the pasted name is the user's");
    let mut bare = self::term();
    let mut out = Vec::new();
    bare.view.paste_text(asked, "late", &mut out);
    assert_eq!(out, []);
}

/// B2: the clipboard goes to the field that asked for it, not to one opened or entered meanwhile.
#[test]
fn a_late_paste_goes_to_no_other_field() {
    let mut term = term();
    term.view.open_quick_switch();
    let asked = term.view.ime_input().unwrap().id();
    let mut out = Vec::new();
    term.view.open_quick_switch(); // closed and opened again
    term.view.paste_text(asked, "late", &mut out);
    term.view.open_new_project();
    term.view.paste_text(asked, "late", &mut out);
    assert_eq!((input_text(&mut term).as_str(), out.as_slice()), ("", &[][..]));
    let name = term.view.ime_input().unwrap().id();
    while term.view.ime_input().is_none_or(|input| input.id() == name) {
        let _next = term.event(&named(crate::input::NamedKey::Tab));
    }
    let before = input_text(&mut term);
    term.view.paste_text(name, "late", &mut out);
    assert_eq!(input_text(&mut term), before, "another field of the same dialog");
}
