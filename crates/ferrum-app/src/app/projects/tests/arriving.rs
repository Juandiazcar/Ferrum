//! What was asked for arrives after the user went elsewhere: their later choice keeps the
//! keyboard, or what they type goes to a program they did not choose.

use ferrum_config::OpenProjectIn;
use ferrum_project::{Axis, SessionKey};
use ferrum_ui::{Command, Placement};

use super::windows::{id, new_window, three, windows};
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

/// A drop within the project is a choice too, made at once.
#[test]
fn a_session_dropped_meanwhile_keeps_the_focus() {
    let mut h = started(PROJECTS_MINOR);
    run(&mut h, Action::Command(Command::NewSession));
    let placement = Placement::Beside(ferrum_ui::Direction::Right);
    let (session_id, target) = (SessionId(2), SessionId(1));
    run(&mut h, Action::PlacePane { session: session_id, target, placement });
    h.daemon(&[session(NEW.0, 1)]);
    assert_eq!(h.app.focused, Some(session_id));
}

/// Window 1 with project 1 in hand, and window 2 with project 2, its sessions 2 and 5.
fn two_windows(settings: Settings) -> Harness {
    let mut h = three(settings);
    new_window(&mut h);
    h.daemon(&[session(5, 2)]);
    assert_eq!(windows(&h), [(Some(1), Some(1)), (Some(2), Some(2))]);
    h
}

/// The second window asked for a session, and one of its project is chosen in the first.
#[test]
fn a_choice_in_another_window_keeps_the_focus_where_it_is_shown() {
    let show = Action::EditProject(id(2), ProjectEdit::Show);
    let choices = [
        (Action::FocusSession(SessionId(5)), 5),
        (Action::OpenInSplit(SessionId(5)), 5),
        (show, 2),
    ];
    let split = Action::SplitPane { session: SessionId(2), axis: Axis::Vertical };
    for ask in [Action::Command(Command::NewSession), split] {
        for (choice, chosen) in choices.clone() {
            for (is_later, focused) in [(true, chosen), (false, NEW.0)] {
                let mut h = two_windows(Settings::default());
                if !is_later {
                    run(&mut h, choice.clone());
                }
                let asked = h.app.with_parked(0, |app| app.dispatch(ask.clone()));
                assert_eq!(asked, None);
                if is_later {
                    run(&mut h, choice.clone());
                }
                h.daemon(&[session(NEW.0, 2)]);
                let expected = [(Some(1), Some(1)), (Some(2), Some(focused))];
                assert_eq!(windows(&h), expected, "{ask:?}, {choice:?}, later: {is_later}");
            }
        }
    }
}

/// A window shows what it asked for while the user chooses in another one, which it does not cover;
/// not after a choice that was made in it and led to the other.
#[test]
fn a_choice_counts_for_the_windows_it_was_part_of() {
    let choice = Action::FocusSession(SessionId(5));
    for (is_made_here, focused) in [(true, 1), (false, NEW.0)] {
        let mut h = two_windows(Settings::default());
        run(&mut h, Action::Command(Command::NewSession));
        if is_made_here {
            run(&mut h, choice.clone());
        } else {
            let made = h.app.with_parked(0, |app| app.dispatch(choice.clone()));
            assert_eq!(made, None);
        }
        h.daemon(&[session(NEW.0, 1)]);
        assert_eq!(windows(&h), [(Some(1), Some(focused)), (Some(2), Some(5))]);
    }
}

/// The first window asked for a session that another one shows, or that a new window would. What
/// the user chose since in any window stays in front.
#[test]
fn what_arrives_for_another_window_does_not_come_before_a_later_choice() {
    let here = Action::EditProject(id(2), ProjectEdit::NewSessionIn(0));
    let mut settings = Settings::default();
    settings.window.open_project_in = OpenProjectIn::NewWindow;
    let answer = DaemonMessage::Answered { request: 1, session: Some(NEW) };
    let new = [project(4, "Scratch"), session(NEW.0, 4), answer];
    for (ask, arrival, shown) in
        [(here, vec![session(NEW.0, 2)], 1), (Action::QuickTerminal, new.to_vec(), 2)]
    {
        for has_chosen in [false, true] {
            let mut h = two_windows(settings.clone());
            run(&mut h, ask.clone());
            h.app.trade(0); // the keyboard goes to the second window
            if has_chosen {
                run(&mut h, Action::FocusSession(SessionId(5)));
            }
            h.app.trade(0);
            h.daemon(&arrival);
            let last = windows(&h).get(shown).copied().and_then(|(_, session)| session);
            assert_eq!(last == Some(NEW.0), !has_chosen, "{ask:?}: {:?}", windows(&h));
            if has_chosen {
                assert_eq!(windows(&h), [(Some(1), Some(1)), (Some(2), Some(5))]);
            }
        }
    }
}
