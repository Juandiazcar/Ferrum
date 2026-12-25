//! What was asked for arrives after the user went elsewhere: their later choice keeps the
//! keyboard, or what they type goes to a program they did not choose.

use ferrum_project::{Axis, SessionKey};
use ferrum_ui::{Command, Placement};

use super::*;

const NEW: SessionId = SessionId(9);

/// Project 1 with sessions 1 and 2, project 2 with session 3; session 1 is focused.
fn started(minor: u16) -> Harness {
    let mut h = harness(minor);
    h.daemon(&[project(1, "one"), project(2, "two")]);
    h.daemon(&[session(1, 1), session(2, 1), session(3, 2), DaemonMessage::Synced]);
    assert_eq!(h.app.focused, Some(SessionId(1)));
    h
}

fn run(h: &mut Harness, action: Action) {
    if let Some(action) = h.app.dispatch(action) {
        assert_eq!(h.app.pane_action(action), None);
    }
}

/// Every way to choose what to show, and the session it shows.
fn choices() -> Vec<(Action, SessionId)> {
    let other = ProjectId(Uuid::from_u128(2));
    vec![
        (Action::FocusSession(SessionId(2)), SessionId(2)),
        (Action::Command(Command::NextSession), SessionId(2)),
        // The one that is shown already is a choice too.
        (Action::Command(Command::GoToSession(1)), SessionId(1)),
        (Action::Command(Command::NextProject), SessionId(3)),
        (Action::EditProject(other, ProjectEdit::Show), SessionId(3)),
        (Action::OpenInSplit(SessionId(2)), SessionId(2)),
    ]
}

#[test]
fn a_later_choice_keeps_the_focus_when_the_new_session_arrives() {
    for (choice, chosen) in choices() {
        let mut h = started(PROJECTS_MINOR);
        run(&mut h, Action::Command(Command::NewSession));
        run(&mut h, choice.clone());
        h.daemon(&[session(NEW.0, 1)]);
        assert_eq!(h.app.focused, Some(chosen), "{choice:?} after asking");
        assert!(h.app.state.has_session(NEW), "it is in the sidebar");

        let mut h = started(PROJECTS_MINOR);
        run(&mut h, choice.clone());
        let project = h.app.shown.unwrap().0.as_u128();
        run(&mut h, Action::Command(Command::NewSession));
        h.daemon(&[session(NEW.0, project)]);
        assert_eq!(h.app.focused, Some(NEW), "{choice:?} before asking");
    }
}

#[test]
fn a_session_that_ends_meanwhile_is_no_choice() {
    let mut h = started(PROJECTS_MINOR);
    run(&mut h, Action::Command(Command::NewSession));
    h.daemon(&[closed(1)]);
    assert_eq!(h.app.focused, Some(SessionId(2)));
    h.daemon(&[session(NEW.0, 1)]);
    assert_eq!(h.app.focused, Some(NEW));
}

#[test]
fn a_later_choice_wins_over_an_answer() {
    let answer = |h: &mut Harness| {
        let session = Some(NEW);
        h.daemon(&[project(4, "Scratch"), super::session(NEW.0, 4)]);
        h.daemon(&[DaemonMessage::Answered { request: 1, session }]);
    };
    let mut h = started(PROJECTS_MINOR);
    run(&mut h, Action::QuickTerminal);
    run(&mut h, Action::FocusSession(SessionId(2)));
    answer(&mut h);
    assert_eq!(h.app.focused, Some(SessionId(2)));
    let mut h = started(PROJECTS_MINOR);
    run(&mut h, Action::FocusSession(SessionId(2)));
    run(&mut h, Action::QuickTerminal);
    answer(&mut h);
    assert_eq!(h.app.focused, Some(NEW));
}

/// The split is made all the same, and the session chosen meanwhile is on one of its panes.
#[test]
fn a_later_choice_keeps_the_focus_when_a_split_arrives() {
    for (choice, panes) in [(None, [1, NEW.0]), (Some(1), [1, NEW.0]), (Some(2), [2, NEW.0])] {
        let mut h = started(PROJECTS_MINOR);
        run(&mut h, Action::SplitPane { session: SessionId(1), axis: Axis::Vertical });
        if let Some(chosen) = choice {
            run(&mut h, Action::FocusSession(SessionId(chosen)));
        }
        h.daemon(&[session(NEW.0, 1)]);
        assert_eq!(h.app.focused, Some(choice.map_or(NEW, SessionId)));
        let shown = h.app.shown_layout().unwrap();
        assert!(panes.iter().all(|n| shown.contains(SessionKey(*n))), "{shown:?}");
    }
}

/// So is a session dropped from another project.
#[test]
fn a_later_choice_keeps_the_focus_when_a_dropped_session_arrives() {
    let project_id = ProjectId(Uuid::from_u128(1));
    let (session_id, target) = (SessionId(3), SessionId(1));
    for (choice, focused) in [(None, 3), (Some(1), 1)] {
        let mut h = started(PROJECTS_MINOR);
        let placement = Placement::Beside(ferrum_ui::Direction::Right);
        run(&mut h, Action::PlacePane { session: session_id, target, placement });
        if let Some(chosen) = choice {
            run(&mut h, Action::FocusSession(SessionId(chosen)));
        }
        let event = ProjectEvent::SessionMoved { session_id, project_id, index: 2 };
        h.daemon(&[DaemonMessage::ProjectEvent(event)]);
        assert_eq!(h.app.focused, Some(SessionId(focused)));
        assert!(h.app.shown_layout().unwrap().contains(SessionKey(3)));
    }
}

/// A 1.2 daemon's project keeps its color, though it is not shown.
#[test]
fn a_later_choice_wins_over_an_older_daemons_project() {
    let mut h = started(PROJECTS_MINOR - 1);
    run(&mut h, Action::QuickTerminal);
    run(&mut h, Action::FocusSession(SessionId(2)));
    h.daemon(&[project(4, strings::SCRATCH)]);
    assert_eq!(h.app.focused, Some(SessionId(2)));
    assert_eq!(h.app.shown, Some(ProjectId(Uuid::from_u128(1))));
}
