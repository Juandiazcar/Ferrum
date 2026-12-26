//! The menus' items: what each asks for, what is disabled, and the keyboard.

use super::*;
use crate::input::Modifiers;
use crate::layout::Platform;
use ferrum_proto::{ProjectId, Uuid};

fn entry(roots: usize) -> ProjectEntry {
    ProjectEntry {
        id: ProjectId(Uuid::from_u128(7)),
        name: "shop".into(),
        color: ferrum_render::Rgb::BLACK,
        icon: None,
        roots: (0..roots).map(|r| format!("/r{r}")).collect(),
        sessions: Vec::new(),
    }
}

fn menu(roots: usize) -> Menu {
    Menu::new(entry(roots), Point::new(0, 0), Protocol::Projects)
}

fn choose(menu: &mut Menu, item: Item, out: &mut Vec<Action>) -> Reply {
    let index = menu.items.iter().position(|row| row.item == item).unwrap();
    let mut ctx = Ctx { platform: Platform::Other, out };
    menu.choose(index, &mut ctx)
}

fn press(menu: &mut Menu, key: Key, modifiers: Modifiers, out: &mut Vec<Action>) -> Reply {
    menu.key(&KeyEvent::press(key, modifiers), &mut Ctx { platform: Platform::Other, out })
}

#[test]
fn items_ask_for_their_edit() {
    let mut out = Vec::new();
    let mut menu = menu(1);
    assert_eq!(menu.items.len(), MAIN.len());
    assert!(matches!(choose(&mut menu, Item::Rename, &mut out), Reply::RenameProject(_)));
    assert!(matches!(choose(&mut menu, Item::Duplicate, &mut out), Reply::Close));
    assert!(matches!(choose(&mut menu, Item::OpenDirectories, &mut out), Reply::Close));
    let id = ProjectId(Uuid::from_u128(7));
    assert_eq!(
        out,
        [
            Action::EditProject(id, ProjectEdit::DuplicateLayout("shop copy".into())),
            Action::EditProject(id, ProjectEdit::NewSessionIn(0)),
        ]
    );
}

#[test]
fn several_roots_and_destructive_items_take_a_second_step() {
    let mut out = Vec::new();
    let mut menu = menu(2);
    assert!(matches!(choose(&mut menu, Item::OpenDirectories, &mut out), Reply::Keep));
    assert_eq!(
        menu.items.iter().map(|row| row.label.as_str()).collect::<Vec<_>>(),
        ["New session in /r0", "New session in /r1"]
    );
    assert!(matches!(choose(&mut menu, Item::OpenIn(1), &mut out), Reply::Close));
    let mut menu = self::menu(1);
    assert!(matches!(choose(&mut menu, Item::Remove, &mut out), Reply::Keep));
    assert!(matches!(choose(&mut menu, Item::Cancel, &mut out), Reply::Close));
    let mut menu = self::menu(1);
    let _reply = choose(&mut menu, Item::Remove, &mut out);
    let _reply = choose(&mut menu, Item::ConfirmRemove, &mut out);
    assert_eq!(
        out.last(),
        Some(&Action::EditProject(ProjectId(Uuid::from_u128(7)), ProjectEdit::Remove))
    );
}

#[test]
fn an_older_daemon_gets_the_items_it_cannot_do_disabled_and_explained() {
    let mut out = Vec::new();
    let mut menu = Menu::new(entry(1), Point::new(0, 0), Protocol::Older);
    for item in [Item::AddDirectory, Item::Duplicate, Item::Remove] {
        assert!(matches!(choose(&mut menu, item, &mut out), Reply::Keep));
        let label = &menu.items.iter().find(|row| row.item == item).unwrap().label;
        assert!(label.ends_with(strings::NEEDS_NEWER_DAEMON), "{label}");
    }
    assert!(out.is_empty(), "nothing is asked of the daemon");
    assert!(matches!(choose(&mut menu, Item::CloseAll, &mut out), Reply::Keep), "available");
}

#[test]
fn the_keyboard_walks_the_items_both_ways_and_chooses() {
    let mut out = Vec::new();
    let mut menu = Menu::new(entry(1), Point::new(0, 0), Protocol::Older);
    menu.controls.elements = (0..menu.items.len())
        .filter(|i| menu.is_available(menu.items[*i].item))
        .map(|id| Element::Control { rect: Rect::default(), id })
        .collect();
    let tab = Key::Named(NamedKey::Tab);
    let _keep = press(&mut menu, tab, Modifiers::NONE, &mut out);
    assert_eq!(menu.controls.ui.focused, Some(0), "New session first");
    let _keep = press(&mut menu, tab, Modifiers::SHIFT, &mut out);
    let last = menu.items.iter().rposition(|row| menu.is_available(row.item));
    assert_eq!(menu.controls.ui.focused, last, "Shift+Tab goes back, skipping disabled items");
    let _keep = press(&mut menu, Key::Named(NamedKey::Down), Modifiers::NONE, &mut out);
    assert_eq!(menu.controls.ui.focused, Some(0), "wrapping");
    let reply = press(&mut menu, Key::Char(' '), Modifiers::NONE, &mut out);
    assert!(matches!(reply, Reply::Close), "Space chooses");
    let new = Action::EditProject(ProjectId(Uuid::from_u128(7)), ProjectEdit::NewSession);
    assert_eq!(out, [new], "in the project of the menu");
}
