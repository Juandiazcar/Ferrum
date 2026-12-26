//! The directory list and the add-directory dialog: keyboard reach, paths the daemon cannot
//! store, and byte caps.

use std::path::PathBuf;

use ferrum_project::MAX_TEXT_BYTES;

use super::super::dirs::entry_cells;
use super::*;
use crate::draw::TextSize;
#[cfg(unix)]
use crate::edit::DirInfo;
use crate::input::{Key, Modifiers, NamedKey};
use crate::layout::Platform;
use crate::widgets::form::Rows;
use ferrum_proto::Uuid;

fn dialog() -> AddDirectory {
    AddDirectory::new(ProjectId(Uuid::from_u128(5)))
}

fn key(dialog: &mut AddDirectory, key: Key, modifiers: Modifiers, out: &mut Vec<Action>) -> Reply {
    dialog.key(&KeyEvent::press(key, modifiers), &mut Ctx { platform: Platform::Other, out })
}

#[test]
fn every_control_is_reachable_by_keyboard_both_ways() {
    let mut out = Vec::new();
    let mut dialog = dialog();
    dialog
        .dirs
        .add(&[PathBuf::from("/w/b")], &mut Ctx { platform: Platform::Other, out: &mut out });
    let mut body = Vec::new();
    let mut rows = Rows::new(Rect::new(0, 0, 400, 400), 10, 1);
    dialog.dirs.layout(&crate::overlay::tests::frame(800), &mut rows, (&mut body, Id::Dir));
    body.extend([Id::Cancel, Id::Add].map(|id| Element::Control { rect: Rect::default(), id }));
    dialog.controls.elements = body;
    let mut seen = Vec::new();
    for _ in 0..7 {
        let _keep = key(&mut dialog, Key::Named(NamedKey::Tab), Modifiers::NONE, &mut out);
        seen.push(dialog.controls.ui.focused.unwrap());
    }
    let expected = [
        Id::Dir(DirId::Add),
        Id::Cancel,
        Id::Add,
        Id::Dir(DirId::Up(0)),
        Id::Dir(DirId::Down(0)),
        Id::Dir(DirId::Remove(0)),
        Id::Dir(DirId::Choose),
    ];
    assert_eq!(seen, expected, "from the path field, in layout order, wrapping");
    let _keep = key(&mut dialog, Key::Named(NamedKey::Enter), Modifiers::NONE, &mut out);
    let Some(Action::PickFolders(crate::edit::PickPurpose::Folders(id))) = out.last() else {
        panic!("{out:?}")
    };
    assert!(dialog.dirs.is_for(*id), "Enter acts on Choose folder(s)");
    let _keep = key(&mut dialog, Key::Named(NamedKey::Tab), Modifiers::SHIFT, &mut out);
    assert_eq!(dialog.controls.ui.focused, Some(Id::Dir(DirId::Remove(0))), "Shift+Tab goes back");
    let _keep = key(&mut dialog, Key::Char(' '), Modifiers::NONE, &mut out);
    assert!(dialog.dirs.entries.is_empty(), "Space acts on Remove");
    assert_eq!(
        dialog.controls.ui.focused,
        Some(Id::Dir(DirId::Path)),
        "the control pressed is gone: the path field has the keyboard"
    );
}

#[cfg(unix)]
#[test]
fn a_path_that_is_not_utf8_is_marked_and_blocks_add() {
    use std::os::unix::ffi::OsStrExt as _;
    let mut out = Vec::new();
    let mut dialog = dialog();
    let path = PathBuf::from(std::ffi::OsStr::from_bytes(b"/w/\xff"));
    dialog
        .dirs
        .add(std::slice::from_ref(&path), &mut Ctx { platform: Platform::Other, out: &mut out });
    assert_eq!(out, [Action::InspectPaths(vec![path.clone()])], "kept as the OS gave it");
    dialog.dirs.inspected(&path, &DirInfo::Directory(None));
    assert_eq!(dialog.dirs.entries[0].info, DirInfo::NotUsable);
    assert!(!dialog.dirs.is_ready(), "the daemon could not store it: Add stays disabled");
}

#[test]
fn the_path_field_takes_bytes_up_to_the_models_cap() {
    let mut list = DirList::default();
    list.path_input().paste(&"é".repeat(MAX_TEXT_BYTES));
    assert_eq!(list.path_input().text().len(), MAX_TEXT_BYTES, "bytes, not characters");
}

/// With more folders than the window has room for.
#[test]
fn tab_reaches_what_is_scrolled_out_of_view() {
    let (mut out, mut dialog) = (Vec::new(), dialog());
    let paths: Vec<PathBuf> = (0..16).map(|at| PathBuf::from(format!("/w/{at}"))).collect();
    dialog.dirs.add(&paths, &mut Ctx { platform: Platform::Other, out: &mut out });
    dialog.layout(&crate::overlay::tests::frame(400));
    let mut seen = Vec::new();
    while seen.last() != Some(&Id::Dir(DirId::Path)) {
        let _keep = key(&mut dialog, Key::Named(NamedKey::Tab), Modifiers::NONE, &mut out);
        dialog.layout(&crate::overlay::tests::frame(400));
        let id = dialog.controls.ui.focused.unwrap();
        assert!(dialog.controls.rect_of(id).is_some(), "{id:?} is in view");
        seen.push(id);
    }
    assert_eq!(seen.len(), 16 * 3 + 5, "every control once: {seen:?}");
}

/// The note beside a path says why *Add* is off: a long path leaves it its room.
#[test]
fn what_is_wrong_with_a_folder_shows_beside_a_long_path() {
    let text = crate::overlay::tests::text();
    let mut dialog = dialog();
    let ctx = &mut Ctx { platform: Platform::Other, out: &mut Vec::new() };
    dialog.dirs.add(&[PathBuf::from("/w")], ctx);
    dialog.layout(&Frame { text: &text, ..crate::overlay::tests::frame(800) });
    let up = dialog.controls.rect_of(Id::Dir(DirId::Up(0))).unwrap();
    let row = dialog.dirs.entry_row(up);
    let note = text.width(strings::NOT_A_FOLDER, TextSize::Small);
    for path in [2, 40, 4096] {
        let path = text.width(&"p".repeat(path), TextSize::Body);
        let (path, beside) = entry_cells(row, (path, note), 8);
        assert!(path.width >= 16 && beside.width >= note, "{path:?} {beside:?}");
        assert!(path.right() < beside.x && beside.right() <= up.x);
    }
    let field = dialog.controls.rect_of(Id::Dir(DirId::Path)).unwrap();
    let hint = text.width(strings::HINT_PICK_FAILED, TextSize::Body);
    assert!(hint + 8 <= field.width, "{hint} {field:?}");
}
