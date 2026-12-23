//! Sidebar logic without a window (`AC-UI-01`, logic part): clicks, double-click rename, drag
//! and drop of projects and sessions.

use std::time::{Duration, Instant};

use ferrum_proto::{SessionId, Uuid};
use ferrum_render::Rgb;

use super::*;
use crate::edit::ProjectEdit;
use crate::input::{Key, KeyEvent, Modifiers, NamedKey};
use crate::layout::Platform;
use crate::model::{ProjectEntry, SessionChips, SessionDetails, SessionEntry, SessionState};
use crate::text_input::TextOutcome;

const HEIGHT: u32 = 28;
const AREA: Rect = Rect::new(0, 36, 248, 840);
const PLACE: Place = Place { area: AREA, height: HEIGHT };
const GESTURES: Gestures = Gestures { drag_threshold: 4, double_click: Duration::from_millis(500) };

fn project(id: u128, sessions: std::ops::RangeInclusive<u64>) -> ProjectEntry {
    let sessions = sessions
        .map(|id| SessionEntry {
            id: SessionId(id),
            name: format!("s{id}"),
            state: SessionState::Running,
            details: SessionDetails::default(),
            chips: SessionChips::default(),
        })
        .collect();
    ProjectEntry {
        id: ProjectId(Uuid::from_u128(id)),
        name: format!("p{id}"),
        color: Rgb::BLACK,
        icon: None,
        roots: vec!["/w".into()],
        sessions,
    }
}

/// p1 with s1, s2; p2 with s3. Rows: header 36, p1 64, s1 92, s2 120, p2 148, s3 176, new 204.
fn model() -> Model {
    Model { projects: vec![project(1, 1..=2), project(2, 3..=3)], ..Model::default() }
}

/// The y in the upper quarter of the row starting at `top`.
fn upper(top: u32) -> u32 {
    top + HEIGHT / 4
}

fn release(
    sidebar: &mut Sidebar,
    model: &Model,
    at: Point,
    when: Instant,
) -> (Released, Vec<Action>) {
    let mut out = Vec::new();
    let row = sidebar.hit(model, AREA, HEIGHT, at);
    let released =
        sidebar.release(model, PLACE, Release { row, at: when, gestures: GESTURES }, &mut out);
    (released, out)
}

fn drag(sidebar: &mut Sidebar, model: &Model, from: Point, to: Point) -> Vec<Action> {
    let row = sidebar.hit(model, AREA, HEIGHT, from).unwrap();
    sidebar.press(row, from);
    assert!(
        !sidebar.drag_to(model, Point::new(from.x, from.y + 1), GESTURES),
        "below the threshold"
    );
    assert!(sidebar.drag_to(model, to, GESTURES));
    assert!(sidebar.is_dragging());
    let (released, out) = release(sidebar, model, to, Instant::now());
    assert_eq!(released, Released::Dropped);
    out
}

#[test]
fn rows_stack_and_clicks_act() {
    let mut sidebar = Sidebar::default();
    let model = model();
    let at = |sidebar: &Sidebar, y| sidebar.hit(&model, AREA, HEIGHT, Point::new(10, y));
    assert_eq!(at(&sidebar, 36), Some(SidebarRow::Header));
    assert_eq!(at(&sidebar, 64), Some(SidebarRow::Project(0)));
    assert_eq!(at(&sidebar, 120), Some(SidebarRow::Session(0, 1)));
    assert_eq!(at(&sidebar, 204), Some(SidebarRow::NewProject));
    assert_eq!(at(&sidebar, 700), None);
    sidebar.press(SidebarRow::Session(0, 0), Point::new(10, 92));
    let (released, out) = release(&mut sidebar, &model, Point::new(10, 120), Instant::now());
    assert_eq!((released, out.len()), (Released::Nothing, 0), "released over another row");
    sidebar.press(SidebarRow::Session(0, 1), Point::new(10, 120));
    let (released, out) = release(&mut sidebar, &model, Point::new(10, 120), Instant::now());
    assert_eq!(released, Released::Clicked(SidebarRow::Session(0, 1)));
    assert_eq!(out, [Action::FocusSession(SessionId(2))]);
    let mut out = Vec::new();
    sidebar.click(&model, SidebarRow::Project(0), &mut out);
    assert_eq!(at(&sidebar, 92), Some(SidebarRow::Project(1)), "collapsed: no session rows");
    sidebar.click(&model, SidebarRow::NewProject, &mut out);
    assert_eq!(out.last(), Some(&Action::Command(Command::NewProject)));
}

#[test]
fn the_more_button_is_the_right_end_of_a_header() {
    let rect = Rect::new(0, 64, 248, HEIGHT);
    assert!(Sidebar::on_more(rect, Point::new(240, 70)));
    assert!(!Sidebar::on_more(rect, Point::new(100, 70)));
}

#[test]
fn a_header_dragged_below_another_reorders_the_projects() {
    let model = model();
    let mut sidebar = Sidebar::default();
    let out = drag(&mut sidebar, &model, Point::new(10, 70), Point::new(10, upper(204)));
    let project = model.projects[0].id;
    assert_eq!(out, [Action::ReorderProject { project, index: 1 }]);
    let out = drag(&mut sidebar, &model, Point::new(10, 150), Point::new(10, upper(64)));
    let project = model.projects[1].id;
    assert_eq!(out, [Action::ReorderProject { project, index: 0 }]);
    let out = drag(&mut sidebar, &model, Point::new(10, 70), Point::new(10, upper(148)));
    assert!(out.is_empty(), "dropped where it was: nothing to ask");
}

#[test]
fn sessions_reorder_and_move_across_projects() {
    let model = model();
    let mut sidebar = Sidebar::default();
    let (s1, p1, p2) = (SessionId(1), model.projects[0].id, model.projects[1].id);
    let lower_s2 = 120 + HEIGHT * 3 / 4;
    let out = drag(&mut sidebar, &model, Point::new(10, 95), Point::new(10, lower_s2));
    assert_eq!(out, [Action::MoveSession { session: s1, project: p1, index: 1 }]);
    let out = drag(&mut sidebar, &model, Point::new(10, 95), Point::new(10, upper(176)));
    assert_eq!(out, [Action::MoveSession { session: s1, project: p2, index: 0 }]);
    let out = drag(&mut sidebar, &model, Point::new(10, 95), Point::new(10, upper(148)));
    assert_eq!(out, [Action::MoveSession { session: s1, project: p2, index: 0 }], "onto a header");
    let out = drag(&mut sidebar, &model, Point::new(10, 95), Point::new(10, upper(120)));
    assert!(out.is_empty(), "just below itself: it stays");
}

#[test]
fn a_double_click_renames_in_place() {
    let model = model();
    let mut sidebar = Sidebar::default();
    let (point, start) = (Point::new(10, 92), Instant::now());
    sidebar.press(SidebarRow::Session(0, 0), point);
    let _first = release(&mut sidebar, &model, point, start);
    sidebar.press(SidebarRow::Session(0, 0), point);
    let (released, _) = release(&mut sidebar, &model, point, start + Duration::from_millis(200));
    assert_eq!(released, Released::DoubleClicked(SidebarRow::Session(0, 0)));
    assert!(sidebar.start_rename(&model, SidebarRow::Session(0, 0), 64));
    let mut out = Vec::new();
    let backspace = KeyEvent::press(Key::Named(NamedKey::Backspace), Modifiers::NONE);
    let _outcome = sidebar.rename_key(&backspace, Platform::Other, &mut out);
    let _outcome =
        sidebar.rename_key(&KeyEvent::typed("x", Modifiers::NONE), Platform::Other, &mut out);
    let enter = KeyEvent::press(Key::Named(NamedKey::Enter), Modifiers::NONE);
    assert_eq!(sidebar.rename_key(&enter, Platform::Other, &mut out), TextOutcome::Submit);
    assert_eq!(out, [Action::RenameSession { session: SessionId(1), name: "sx".into() }]);
    assert!(sidebar.renaming().is_none());
}

#[test]
fn a_double_click_on_a_header_renames_without_collapsing() {
    let model = model();
    let mut sidebar = Sidebar::default();
    let (point, start) = (Point::new(10, 70), Instant::now());
    sidebar.press(SidebarRow::Project(0), point);
    let _first = release(&mut sidebar, &model, point, start);
    assert!(sidebar.collapsed.contains(&model.projects[0].id), "a click collapses");
    sidebar.press(SidebarRow::Project(0), point);
    let (released, _) = release(&mut sidebar, &model, point, start + Duration::from_millis(200));
    assert_eq!(released, Released::DoubleClicked(SidebarRow::Project(0)));
    assert!(sidebar.collapsed.is_empty(), "the double-click leaves the group as it was");
}

#[test]
fn renames_keep_unchanged_names_and_refuse_empty_project_names() {
    let model = model();
    let mut sidebar = Sidebar::default();
    let mut out = Vec::new();
    assert!(sidebar.start_rename(&model, SidebarRow::Project(0), 64));
    sidebar.finish_rename(&mut out);
    assert!(out.is_empty(), "unchanged");
    assert!(sidebar.start_rename(&model, SidebarRow::Project(0), 64));
    let escape = KeyEvent::press(Key::Named(NamedKey::Escape), Modifiers::NONE);
    let _outcome = sidebar.rename_key(&escape, Platform::Other, &mut out);
    assert!(out.is_empty() && sidebar.renaming().is_none(), "Escape keeps the old name");
    assert!(sidebar.start_rename(&model, SidebarRow::Project(1), 64));
    let _outcome =
        sidebar.rename_key(&KeyEvent::typed("!", Modifiers::NONE), Platform::Other, &mut out);
    sidebar.finish_rename(&mut out);
    let project = model.projects[1].id;
    assert_eq!(out, [Action::EditProject(project, ProjectEdit::Rename("p2!".into()))]);
    assert!(sidebar.start_rename(&model, SidebarRow::Project(1), 64));
    for _ in 0.."p2".len() {
        let backspace = KeyEvent::press(Key::Named(NamedKey::Backspace), Modifiers::NONE);
        let _outcome = sidebar.rename_key(&backspace, Platform::Other, &mut out);
    }
    let enter = KeyEvent::press(Key::Named(NamedKey::Enter), Modifiers::NONE);
    let _outcome = sidebar.rename_key(&enter, Platform::Other, &mut out);
    assert_eq!(out.len(), 1, "an empty project name is refused: nothing is asked");
    assert!(sidebar.rename_session(&model, SessionId(3), 64), "F2 on the focused session");
    assert!(matches!(sidebar.renaming(), Some((RenameTarget::Session(SessionId(3)), _))));
}

#[test]
fn row_heights_follow_the_density() {
    let metrics = Chrome::default();
    assert_eq!(row_height(RowDensity::Comfortable, &metrics, Scale::ONE), 28);
    assert_eq!(row_height(RowDensity::Compact, &metrics, Scale::new(2.0).unwrap()), 48);
}

/// `FR-UI-007`: the settings are one click away with any titlebar, no shortcut and any number of
/// projects, in the rail too.
#[test]
fn the_settings_are_always_at_the_bottom() {
    let sidebar = Sidebar::default();
    let mut long = model();
    let session = long.projects[0].sessions[0].clone();
    long.projects[0].sessions = vec![session; 200];
    for (model, height) in [(&Model::default(), 300), (&long, 300), (&long, 20)] {
        let area = Rect::new(0, 36, 48, height);
        let bottom = Point { x: 20, y: area.bottom() - 1 };
        assert_eq!(sidebar.hit(model, area, 28, bottom), Some(SidebarRow::Settings));
    }
    let mut out = Vec::new();
    Sidebar::default().click(&long, SidebarRow::Settings, &mut out);
    assert_eq!(out, [Action::Command(Command::Settings)]);
}
