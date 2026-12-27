//! The sidebar's window flows without a window (`AC-UI-01` logic part, `FR-PROJ-002`,
//! `FR-PROJ-006`, `docs/09` §2–3): the new-project dialog, the quick switch, the header menu,
//! middle-click, `F2`, the tooltip and the empty state, as events in and actions out.

use std::path::PathBuf;
use std::time::{Duration, Instant};

use ferrum_config::{Keybindings, Settings};
use ferrum_proto::{ProjectId, SessionId, Uuid};
use ferrum_render::font::{Family, Fonts};
use ferrum_render::{Glyphs, Rgb};

use super::*;
use crate::edit::{DirInfo, DraftArrangement, PickPurpose, ProjectDraft, ProjectEdit};
use crate::input::{Key, KeyEvent, Modifiers, NamedKey};
use crate::model::{ProjectEntry, SessionChips, SessionDetails, SessionEntry, SessionState};
use crate::widgets::sidebar::SidebarRow;
use crate::widgets::{Click, PointerButton};
use crate::{Keymap, Theme};

pub(super) const SIZE: (u32, u32) = (1440, 900);

pub(super) fn session(id: u64, name: &str) -> SessionEntry {
    let details = SessionDetails {
        cwd: Some("/w".into()),
        profile: "zsh".into(),
        process: Some((7, 100)),
        ..SessionDetails::default()
    };
    SessionEntry {
        id: SessionId(id),
        name: name.into(),
        state: SessionState::Running,
        details,
        chips: SessionChips::default(),
    }
}

pub(super) fn model() -> Model {
    let project = ProjectEntry {
        id: ProjectId(Uuid::from_u128(1)),
        name: "Helpdesk".into(),
        color: Rgb::new(232, 89, 12),
        icon: None,
        roots: vec!["/w/front".into(), "/w/back".into()],
        sessions: vec![session(1, "backend"), session(2, "logs")],
    };
    Model {
        projects: vec![project],
        shown: Some(ProjectId(Uuid::from_u128(1))),
        focused: Some(SessionId(1)),
        is_connected: true,
        ..Model::default()
    }
}

pub(super) fn window(model: Model) -> WindowView {
    let keymap = Keymap::new(Platform::Other, &Keybindings::default());
    let style = WindowStyle { platform: Platform::Other, titlebar: TitlebarStyle::Custom };
    let settings = Settings::default();
    let mut view = WindowView::new(style, &settings, Theme::ferrum_dark().unwrap(), keymap);
    let mut out = Vec::new();
    view.handle(&UiEvent::Resized { size: SIZE, scale_factor: 1.0 }, &mut out);
    let glyphs = Glyphs::new(Fonts::new(Family::Embedded, None).unwrap(), 3 << 20);
    view.prepare(&glyphs, &mut out).unwrap();
    view.set_model(model);
    view
}

pub(super) fn key(view: &mut WindowView, event: KeyEvent<'_>) -> Vec<Action> {
    let mut out = Vec::new();
    view.handle(&UiEvent::Key(event), &mut out);
    out
}

pub(super) fn typed(view: &mut WindowView, text: &str) {
    for ch in text.chars() {
        let mut buffer = [0; 4];
        let _out = key(view, KeyEvent::typed(ch.encode_utf8(&mut buffer), Modifiers::NONE));
    }
}

pub(super) fn named(view: &mut WindowView, named: NamedKey, modifiers: Modifiers) -> Vec<Action> {
    key(view, KeyEvent::press(Key::Named(named), modifiers))
}

pub(super) fn press(view: &mut WindowView, button: PointerButton, point: Point) -> Vec<Action> {
    let mut out = Vec::new();
    let click = Click { button, point, at: Instant::now() };
    view.handle(&UiEvent::Button(click, ButtonState::Pressed), &mut out);
    view.handle(&UiEvent::Button(click, ButtonState::Released), &mut out);
    out
}

pub(super) fn row_center(view: &WindowView, row: SidebarRow) -> Point {
    let rect = view.sidebar.rect_of(&view.model, view.sidebar_place(), row).unwrap();
    Point::new(rect.x + rect.width / 3, rect.y + rect.height / 2)
}

#[test]
fn the_new_project_dialog_creates_a_project_from_dropped_folders() {
    let mut view = window(model());
    let ctrl_shift = Modifiers::CTRL.with(Modifiers::SHIFT);
    let _opened = key(&mut view, KeyEvent::press(Key::Char('n'), ctrl_shift));
    assert!(matches!(view.layers.overlay, Some(Overlay::NewProject(_))), "Ctrl+Shift+N");
    let mut out = Vec::new();
    let paths = [PathBuf::from("/w/shop"), PathBuf::from("/w/readme.md")];
    let terminal = Point::new(view.layout.terminal.x + 5, view.layout.terminal.y + 5);
    view.drop_paths(&paths, Some(terminal), &mut out);
    assert!(out.is_empty(), "a drop on the terminal area is not a new project (FR-PROJ-002)");
    let sidebar = Point::new(view.layout.sidebar.x + 5, view.layout.sidebar.y + 5);
    view.drop_paths(&paths, Some(sidebar), &mut out);
    assert_eq!(out[0], Action::InspectPaths(vec!["/w/shop".into(), "/w/readme.md".into()]));
    view.paths_inspected(&[
        ("/w/shop".into(), DirInfo::Directory(Some("main".into()))),
        ("/w/readme.md".into(), DirInfo::NotADirectory),
    ]);
    let out = named(&mut view, NamedKey::Enter, Modifiers::NONE);
    assert!(!out.iter().any(|a| matches!(a, Action::CreateProject(_))), "a file is not a root");
    view.paths_inspected(&[("/w/readme.md".into(), DirInfo::Directory(None))]);
    let out = named(&mut view, NamedKey::Enter, Modifiers::NONE);
    let draft = ProjectDraft {
        name: "shop".into(),
        roots: vec!["/w/shop".into(), "/w/readme.md".into()],
        color: view.theme.chrome.accent,
        icon: None,
        recipe: Vec::new(),
        arrangement: DraftArrangement::Single,
    };
    assert!(out.contains(&Action::CreateProject(draft)), "named after the first folder: {out:?}");
    assert!(view.layers.overlay.is_none());
}

/// What the folder picker is asked for by *Choose folder(s)…* of the new-project dialog.
fn choose(view: &mut WindowView) -> PickPurpose {
    let mut out = Vec::new();
    let _open = view.with_overlay(&mut out, |overlay, ctx| {
        let Overlay::NewProject(dialog) = overlay else { panic!("no new-project dialog") };
        dialog.choose_folders(ctx);
        crate::overlay::Reply::Keep
    });
    match out.first() {
        Some(Action::PickFolders(purpose)) => *purpose,
        other => panic!("{other:?}"),
    }
}

/// A picker is another process: it can answer after its dialog closed and another opened.
#[test]
fn a_late_answer_of_the_folder_picker_fills_no_other_dialog() {
    let mut view = window(model());
    view.open_new_project();
    let asked = choose(&mut view);
    let _closed = named(&mut view, NamedKey::Escape, Modifiers::NONE);
    view.open_new_project();
    let mut out = Vec::new();
    view.folders_picked(asked, &["/w/a".into()], &mut out);
    view.picker_failed(asked, &mut out);
    assert_eq!(out, [Action::Redraw, Action::Redraw], "no folder is inspected");
    assert_eq!(view.ime_input().map(|input| input.text().to_owned()), Some(String::new()));
}

#[test]
fn escape_closes_a_dialog_and_the_picker_fills_it() {
    let mut view = window(model());
    view.open_new_project();
    let asked = choose(&mut view);
    let mut out = Vec::new();
    view.folders_picked(asked, &["/w/a".into()], &mut out);
    assert_eq!(out.first(), Some(&Action::InspectPaths(vec!["/w/a".into()])));
    let _closed = named(&mut view, NamedKey::Escape, Modifiers::NONE);
    assert!(view.layers.overlay.is_none());
}

#[test]
fn the_quick_switch_finds_and_focuses_a_session() {
    let mut view = window(model());
    let _opened = key(&mut view, KeyEvent::press(Key::Char('p'), Modifiers::CTRL));
    assert!(matches!(view.layers.overlay, Some(Overlay::QuickSwitch(_))), "Ctrl+P (FR-PROJ-006)");
    typed(&mut view, "logs");
    view.layout_overlay();
    let out = named(&mut view, NamedKey::Enter, Modifiers::NONE);
    assert!(out.contains(&Action::FocusSession(SessionId(2))), "{out:?}");
}

#[test]
fn header_menus_middle_click_and_f2() {
    let mut view = window(model());
    let header = row_center(&view, SidebarRow::Project(0));
    let _opened = press(&mut view, PointerButton::Right, header);
    assert!(matches!(view.layers.overlay, Some(Overlay::Menu(_))), "right-click opens the menu");
    let _closed = named(&mut view, NamedKey::Escape, Modifiers::NONE);
    assert!(view.layers.overlay.is_none());
    let logs = row_center(&view, SidebarRow::Session(0, 1));
    let out = press(&mut view, PointerButton::Middle, logs);
    assert!(out.contains(&Action::CloseSession(SessionId(2))), "middle-click closes");
    let _renaming = named(&mut view, NamedKey::F(2), Modifiers::NONE);
    typed(&mut view, "-api");
    let out = named(&mut view, NamedKey::Enter, Modifiers::NONE);
    let name = "backend-api".to_owned();
    assert!(out.contains(&Action::RenameSession { session: SessionId(1), name }), "{out:?}");
}

#[test]
fn the_menu_renames_a_project_in_place() {
    let mut view = window(model());
    let header = row_center(&view, SidebarRow::Project(0));
    let _opened = press(&mut view, PointerButton::Right, header);
    let _new = named(&mut view, NamedKey::Down, Modifiers::NONE);
    let _down = named(&mut view, NamedKey::Down, Modifiers::NONE);
    let _rename = named(&mut view, NamedKey::Enter, Modifiers::NONE);
    typed(&mut view, "2");
    let out = named(&mut view, NamedKey::Enter, Modifiers::NONE);
    let edit = ProjectEdit::Rename("Helpdesk2".into());
    assert!(out.contains(&Action::EditProject(ProjectId(Uuid::from_u128(1)), edit)), "{out:?}");
}

#[test]
fn a_session_tooltip_waits_for_the_delay() {
    let mut view = window(model());
    let mut out = Vec::new();
    view.handle(&UiEvent::PointerMoved(row_center(&view, SidebarRow::Session(0, 0))), &mut out);
    assert!(out.contains(&Action::StartTimer(Duration::from_millis(500))));
    assert!(view.timer(100 + 61));
    let (tooltip, _) = view.layers.tooltip.as_ref().unwrap();
    assert_eq!(tooltip.lines()[3..], ["PID: 7".to_owned(), "uptime: 0h 01m 01s".to_owned()]);
    view.handle(&UiEvent::PointerMoved(row_center(&view, SidebarRow::Project(0))), &mut out);
    assert!(view.layers.tooltip.is_none(), "it goes when the pointer leaves the item");
    assert!(!view.timer(200), "a late timer shows nothing");
}

#[test]
fn the_empty_state_offers_folders_and_a_quick_terminal() {
    let mut view = window(Model { is_connected: true, ..Model::default() });
    let (_, buttons) = view.empty_card().unwrap();
    let center = |rect: Rect| Point::new(rect.x + rect.width / 2, rect.y + rect.height / 2);
    let out = press(&mut view, PointerButton::Left, center(buttons[1].1));
    assert!(out.contains(&Action::QuickTerminal));
    let out = press(&mut view, PointerButton::Left, center(buttons[0].1));
    assert!(out.iter().any(|a| matches!(a, Action::PickFolders(PickPurpose::Folders(_)))));
    assert!(matches!(view.layers.overlay, Some(Overlay::NewProject(_))));
    assert!(window(model()).empty_card().is_none(), "projects: no card");
}

#[test]
fn enter_on_a_focused_sidebar_item_renames_on_macos() {
    let keymap = Keymap::new(Platform::Mac, &Keybindings::default());
    let style = WindowStyle { platform: Platform::Mac, titlebar: TitlebarStyle::Custom };
    let mut view =
        WindowView::new(style, &Settings::default(), Theme::ferrum_dark().unwrap(), keymap);
    view.set_model(model());
    view.set_focus(Some(FocusStop::Row(SidebarRow::Session(0, 1))));
    let _renaming = named(&mut view, NamedKey::Enter, Modifiers::NONE);
    typed(&mut view, "2");
    let out = named(&mut view, NamedKey::Enter, Modifiers::NONE);
    let name = "logs2".to_owned();
    assert!(out.contains(&Action::RenameSession { session: SessionId(2), name }), "{out:?}");
}

/// *Create* on a project over a limit says so in the status bar and leaves the dialog open. A
/// daemon before 1.7 may have another limit, so it is asked.
#[test]
fn a_project_over_a_limit_is_told_in_the_window() {
    let now = ferrum_proto::SETTINGS_MINOR;
    for (minor, is_refused) in [(now, true), (now - 1, false)] {
        let mut view = window(model());
        view.set_protocol_minor(minor);
        view.settings.limits.max_roots = ferrum_config::MaxRoots::new(1).unwrap();
        view.open_new_project();
        let asked = choose(&mut view);
        let paths: [PathBuf; 2] = ["/w/a".into(), "/w/b".into()];
        view.folders_picked(asked, &paths, &mut Vec::new());
        view.paths_inspected(&paths.map(|path| (path, DirInfo::Directory(None))));
        let out = named(&mut view, NamedKey::Enter, Modifiers::NONE);
        assert_eq!(view.notice().is_some(), is_refused, "1.{minor}: {:?}", view.notice());
        assert_eq!(view.layers.overlay.is_some(), is_refused, "1.{minor}");
        let is_asked = out.iter().any(|action| matches!(action, Action::CreateProject(_)));
        assert_eq!(is_asked, !is_refused, "1.{minor}");
    }
}
