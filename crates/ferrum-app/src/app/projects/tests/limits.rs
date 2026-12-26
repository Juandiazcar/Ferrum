//! A session, folder or project over a limit is told in the window, wherever it is asked for.

use ferrum_config::{MaxRoots, MaxSessions};
use ferrum_project::Axis;
use ferrum_proto::SETTINGS_MINOR;
use ferrum_ui::Command;

use super::seen::open;
use super::*;

/// A window on a daemon of protocol 1.`minor`, its project having all the sessions and folders that
/// the settings allow.
fn full(minor: u16) -> Harness {
    let mut settings = Settings::default();
    settings.projects.limits.max_sessions = MaxSessions::new(1).unwrap();
    settings.projects.limits.max_roots = MaxRoots::new(1).unwrap();
    let mut h = harness_with(minor, settings);
    let _asked = open(&mut h.app);
    h.daemon(&[project(1, "work"), session(1, 1), DaemonMessage::Synced]);
    let _earlier = h.sent();
    h
}

fn notice(h: &Harness) -> Option<String> {
    h.app.window.as_ref().unwrap().view.notice().map(str::to_owned)
}

fn work() -> ProjectId {
    ProjectId(Uuid::from_u128(1))
}

#[test]
fn what_a_full_project_cannot_take_is_told_and_not_asked_for() {
    let (session, axis) = (SessionId(1), Axis::Vertical);
    let more = |edit| Action::EditProject(work(), edit);
    let sessions = strings::NO_ROOM_FOR_SESSION;
    for (action, text) in [
        (Action::Command(Command::NewSession), sessions),
        (Action::SplitPane { session, axis }, sessions),
        (more(ProjectEdit::NewSessionIn(0)), sessions),
        (more(ProjectEdit::NewSession), sessions),
        (more(ProjectEdit::AddRoots(vec!["/more".into()])), strings::TOO_MANY_FOLDERS),
    ] {
        let mut h = full(SETTINGS_MINOR);
        assert_eq!(h.app.dispatch(action.clone()), None);
        assert!(h.sent().is_empty(), "{action:?}");
        assert_eq!(notice(&h), Some(text.replace(strings::COUNT, "1")), "{action:?}");
        assert_eq!(h.app.pending.awaiting, None, "{action:?} waits for nothing");

        // An older daemon keeps the settings it started with: only it knows.
        let mut h = full(SETTINGS_MINOR - 1);
        assert_eq!(h.app.dispatch(action.clone()), None);
        assert_eq!((h.sent().len(), notice(&h)), (1, None), "{action:?}");
    }
}

/// A folder that is there already adds nothing.
#[test]
fn a_folder_of_a_full_project_is_no_other_one() {
    let mut h = full(SETTINGS_MINOR);
    h.act(Action::EditProject(work(), ProjectEdit::AddRoots(vec!["/w".into()])));
    assert_eq!((h.sent().len(), notice(&h)), (1, None));

    // Nor in a project that is over the limit, which was lowered.
    let texts = vec![Text::new("/w"), Text::new("/b")];
    let change = ProjectChange::SetRoots(List::new(texts).unwrap());
    let project_id = work();
    h.daemon(&[DaemonMessage::ProjectEvent(ProjectEvent::Updated { project_id, change })]);
    h.act(Action::EditProject(work(), ProjectEdit::AddRoots(vec!["/b".into()])));
    assert_eq!((h.sent().len(), notice(&h)), (1, None));
}

/// Only the answer to what this window asked, about a project that is still there.
#[test]
fn another_answer_is_not_told() {
    let answer = |request| DaemonMessage::Answered { request, session: None };
    let mut h = full(SETTINGS_MINOR);
    h.act(Action::QuickTerminal);
    h.daemon(&[answer(7)]);
    assert_eq!(notice(&h), None);
    h.daemon(&[answer(1)]);
    assert!(notice(&h).is_some());

    let mut h = full(SETTINGS_MINOR);
    let project_id = ProjectId(Uuid::from_u128(2));
    h.daemon(&[project(2, "empty")]);
    h.app.show_project(project_id);
    h.daemon(&[DaemonMessage::ProjectEvent(ProjectEvent::Removed { project_id }), answer(1)]);
    assert_eq!(notice(&h), None);
}

#[test]
fn an_answer_without_a_session_is_told_when_nothing_was_started() {
    let draft = ProjectDraft {
        name: "Shop".into(),
        roots: vec!["/w".into()],
        color: ferrum_render::Rgb::new(1, 2, 3),
        icon: None,
        recipe: Vec::new(),
        arrangement: DraftArrangement::Single,
    };
    let copy = ProjectEdit::DuplicateLayout("copy".into());
    let refused = DaemonMessage::Answered { request: 1, session: None };
    for action in [
        Action::QuickTerminal,
        Action::CreateProject(draft),
        Action::EditProject(work(), copy.clone()),
    ] {
        let mut h = full(SETTINGS_MINOR);
        assert_eq!(h.app.dispatch(action.clone()), None);
        h.daemon(std::slice::from_ref(&refused));
        assert_eq!(notice(&h).as_deref(), Some(strings::NOTHING_STARTED), "{action:?}");
    }
    // The copy of a project without a layout starts nothing, but is made.
    let mut h = full(SETTINGS_MINOR);
    h.act(Action::EditProject(work(), copy));
    h.daemon(&[project(2, "copy"), refused.clone()]);
    assert_eq!(notice(&h), None);

    // An opened project, whose recipe may be over a limit.
    for (others, is_told) in [(None, true), (Some(session(7, 2)), false)] {
        let mut h = full(SETTINGS_MINOR);
        h.daemon(&[project(2, "empty")]);
        h.app.show_project(ProjectId(Uuid::from_u128(2)));
        assert!(matches!(&h.sent()[..], [ClientMessage::OpenProject { request: 1, .. }]));
        h.daemon(others.as_slice()); // another window started one
        h.daemon(std::slice::from_ref(&refused));
        assert_eq!(notice(&h).is_some(), is_told);
    }
}
