//! Splits through the daemon (`AC-UI-01` split and moving panes, `FR-PROJ-005`): what the window's
//! pane actions send, what the window shows meanwhile, and the daemon's layout events, against a
//! fake daemon through the real IPC thread. Every test runs against a protocol 1.0 and a 1.3
//! daemon: only 1.0 messages are used (`CreateSession`, `MoveSession`, `SaveLayout`).

use ferrum_project::{Axis, Layout as Tree, SessionKey, Side};
use ferrum_ui::{Direction, Placement};

use super::*;

const PROJECT: u128 = 1;
const OTHER: u128 = 2;
/// The protocol minors every test runs against.
const MINORS: [u16; 2] = [0, PROJECTS_MINOR];

fn id() -> ProjectId {
    ProjectId(Uuid::from_u128(PROJECT))
}

fn pane(n: u64) -> Tree {
    Tree::Pane { session: SessionKey(n) }
}

fn tree(first: u64, second: u64, axis: Axis) -> Tree {
    let mut tree = pane(first);
    assert!(tree.split(SessionKey(first), SessionKey(second), axis, Side::After));
    tree
}

fn save_in(project: ProjectId, tree: &Tree) -> ClientMessage {
    let layout = ferrum_daemon::layout::to_proto(Some(tree));
    ClientMessage::SaveLayout { project_id: project, layout }
}

fn save(tree: &Tree) -> ClientMessage {
    save_in(id(), tree)
}

fn echo(tree: &Tree) -> DaemonMessage {
    let layout = ferrum_daemon::layout::to_proto(Some(tree));
    DaemonMessage::LayoutEvent { project_id: id(), layout }
}

/// A daemon of protocol 1.`minor` with project 1 and its sessions, the first focused.
fn started(minor: u16, sessions: &[u64]) -> Harness {
    started_with(minor, sessions, Settings::default())
}

fn started_with(minor: u16, sessions: &[u64], settings: Settings) -> Harness {
    let mut h = harness_with(minor, settings);
    state(&mut h, sessions, None);
    let _earlier = h.sent();
    h
}

/// The daemon's state after `Welcome`: project 1 with `sessions` and `layout`, then `Synced`.
fn state(h: &mut Harness, sessions: &[u64], layout: Option<&Tree>) {
    h.daemon(&[project(PROJECT, "work")]);
    let created: Vec<_> = sessions.iter().map(|&s| session(s, PROJECT)).collect();
    h.daemon(&created);
    if let Some(layout) = layout {
        h.daemon(&[echo(layout)]);
    }
    h.daemon(&[DaemonMessage::Synced]);
}

#[test]
fn a_split_creates_a_session_and_stores_it_beside_the_pane() {
    for minor in MINORS {
        let mut h = started(minor, &[1]);
        let split = Action::SplitPane { session: SessionId(1), axis: Axis::Vertical };
        assert_eq!(h.app.pane_action(split), None);
        let kind = SessionKind::Terminal;
        let create = ClientMessage::CreateSession { project_id: id(), kind, root: 0 };
        assert_eq!(h.sent(), [create], "1.{minor}");
        h.daemon(&[session(2, PROJECT)]);
        let split = tree(1, 2, Axis::Vertical);
        assert_eq!(h.sent(), [save(&split)], "1.{minor}: the new pane below the first");
        assert_eq!(h.app.focused, Some(SessionId(2)), "the new pane has the focus");
        assert_eq!(h.app.shown_layout(), Some(split.clone()), "shown before the echo");
        h.daemon(&[echo(&split)]);
        assert_eq!(h.app.shown_layout(), Some(split));
    }
}

#[test]
fn the_daemons_layout_is_shown_and_a_session_outside_it_takes_the_focused_pane() {
    for minor in MINORS {
        let mut h = started(minor, &[1, 2, 3]);
        let both = tree(1, 2, Axis::Horizontal);
        h.daemon(&[echo(&both)]);
        assert_eq!(h.app.shown_layout(), Some(both), "1.{minor}");
        h.app.focus(SessionId(2));
        assert!(h.sent().is_empty(), "1.{minor}: a shown pane is focused, nothing stored");
        h.app.focus(SessionId(3)); // a sidebar click (`docs/09` §2: shows it in the active pane)
        let replaced = tree(1, 3, Axis::Horizontal);
        assert_eq!(h.sent(), [save(&replaced)], "1.{minor}");
        h.daemon(&[echo(&replaced), closed(3), echo(&pane(1))]);
        assert_eq!(h.app.focused, Some(SessionId(1)), "1.{minor}: the first pane takes over");
        h.daemon(&[echo(&tree(1, 9, Axis::Horizontal))]);
        assert_eq!(h.app.shown_layout(), Some(pane(1)), "1.{minor}: an unknown session");
    }
}

/// *Hide pane* (Q-60): only the layout changes, so the program goes on. A click brings the session
/// back in the active pane, a split beside it.
#[test]
fn a_hidden_session_runs_on_and_comes_back() {
    for minor in MINORS {
        let mut h = started(minor, &[1, 2]);
        let both = tree(1, 2, Axis::Horizontal);
        h.daemon(&[echo(&both)]);
        let hide = |h: &mut Harness| {
            h.app.focus(SessionId(1));
            h.app.pane_action(Action::SaveLayout(pane(1)));
            assert_eq!(h.sent(), [save(&pane(1))], "1.{minor}: nothing ends it");
            h.daemon(&[echo(&pane(1))]);
            assert_eq!(h.app.shown_layout(), Some(pane(1)));
            assert_eq!(h.app.state.sessions_of(id()).len(), 2, "1.{minor}: in the sidebar");
        };
        hide(&mut h);
        h.app.pane_action(Action::OpenInSplit(SessionId(2)));
        assert_eq!(h.sent(), [save(&both)], "1.{minor}: beside the active pane");
        hide(&mut h);
        h.app.focus(SessionId(2));
        assert_eq!(h.sent(), [save(&pane(2))], "1.{minor}: in the active pane");
    }
}

#[test]
fn a_dropped_session_lands_beside_or_in_place_of_the_pane() {
    for minor in MINORS {
        let mut h = started(minor, &[1, 2, 3]);
        h.daemon(&[echo(&tree(1, 2, Axis::Horizontal))]);
        let left = Placement::Beside(Direction::Left);
        let place = |session, target, placement| Action::PlacePane {
            session: SessionId(session),
            target: SessionId(target),
            placement,
        };
        h.app.pane_action(place(3, 2, left));
        let mut expected = tree(1, 2, Axis::Horizontal);
        assert!(expected.split(SessionKey(2), SessionKey(3), Axis::Horizontal, Side::Before));
        assert_eq!(h.sent(), [save(&expected)], "1.{minor}");
        assert_eq!(h.app.focused, Some(SessionId(3)));
        h.app.pane_action(place(1, 2, Placement::Swap));
        assert!(expected.swap(SessionKey(1), SessionKey(2)));
        assert_eq!(h.sent(), [save(&expected)], "1.{minor}: center, the two trade places");
        h.app.pane_action(place(1, 3, Placement::Beside(Direction::Down)));
        let mut moved = expected.clone().without(SessionKey(1)).unwrap();
        assert!(moved.split(SessionKey(3), SessionKey(1), Axis::Vertical, Side::After));
        assert_eq!(h.sent(), [save(&moved)], "1.{minor}: a shown pane moves out of its place");
    }
}

#[test]
fn a_session_of_another_project_moves_in_before_it_is_placed() {
    for minor in MINORS {
        let mut h = started(minor, &[1]);
        h.daemon(&[project(OTHER, "other"), session(5, OTHER)]);
        let _earlier = h.sent();
        let right = Placement::Beside(Direction::Right);
        let place =
            Action::PlacePane { session: SessionId(5), target: SessionId(1), placement: right };
        h.app.pane_action(place);
        let moved =
            ClientMessage::MoveSession { session_id: SessionId(5), project_id: id(), index: 1 };
        assert_eq!(h.sent(), [moved], "1.{minor}");
        let event =
            ProjectEvent::SessionMoved { session_id: SessionId(5), project_id: id(), index: 1 };
        h.daemon(&[DaemonMessage::ProjectEvent(event)]);
        assert_eq!(h.sent(), [save(&tree(1, 5, Axis::Horizontal))], "1.{minor}");
    }
}

#[test]
fn open_in_split_puts_a_hidden_session_right_of_its_projects_pane() {
    for minor in MINORS {
        let mut h = started(minor, &[1, 2]);
        h.daemon(&[project(OTHER, "other"), session(5, OTHER), session(6, OTHER)]);
        let _earlier = h.sent();
        h.app.pane_action(Action::OpenInSplit(SessionId(2)));
        let sent = h.sent();
        assert_eq!(sent, [save(&tree(1, 2, Axis::Horizontal))], "1.{minor}: docs/09 §6");
        h.app.pane_action(Action::OpenInSplit(SessionId(1)));
        assert!(h.sent().is_empty(), "1.{minor}: a shown session is focused only");
        assert_eq!(h.app.focused, Some(SessionId(1)));
        // Another project's session opens in a split there, and that project is shown.
        h.app.pane_action(Action::OpenInSplit(SessionId(6)));
        let other = ProjectId(Uuid::from_u128(OTHER));
        assert_eq!(h.sent(), [save_in(other, &tree(5, 6, Axis::Horizontal))], "1.{minor}");
        assert_eq!((h.app.shown, h.app.focused), (Some(other), Some(SessionId(6))));
    }
}

#[test]
fn stale_echoes_never_step_back_and_a_refusal_resyncs() {
    for minor in MINORS {
        let mut h = started(minor, &[1, 2]);
        let stored = tree(1, 2, Axis::Horizontal);
        h.daemon(&[echo(&stored)]);
        let ratio = |r| {
            let mut t = tree(1, 2, Axis::Horizontal);
            assert!(t.set_ratio(0, r));
            t
        };
        h.app.pane_action(Action::SaveLayout(ratio(600)));
        h.app.pane_action(Action::SaveLayout(ratio(700)));
        h.daemon(&[echo(&ratio(600))]);
        assert_eq!(h.app.shown_layout(), Some(ratio(700)), "1.{minor}: the older echo is skipped");
        h.daemon(&[echo(&ratio(700))]);
        assert_eq!(h.app.shown_layout(), Some(ratio(700)));
        // A save the daemon refuses is answered with the layout it keeps: the window follows.
        h.app.pane_action(Action::SaveLayout(ratio(800)));
        h.daemon(&[echo(&ratio(700))]);
        assert_eq!(h.app.shown_layout(), Some(ratio(700)), "1.{minor}: resynced");
    }
}

#[test]
fn with_restore_last_layout_off_a_project_opens_on_one_pane_and_its_file_is_kept() {
    for minor in MINORS {
        let mut settings = Settings::default();
        settings.projects.restore_last_layout = false;
        let mut h = harness_with(minor, settings);
        let stored = tree(1, 2, Axis::Horizontal);
        state(&mut h, &[1, 2], Some(&stored));
        assert_eq!(h.app.shown_layout(), None, "1.{minor}: one pane, not the stored layout");
        let sent = h.sent();
        assert!(sent.iter().all(|m| !matches!(m, ClientMessage::SaveLayout { .. })), "{sent:?}");
        // A reconnect (the daemon restarted) still opens on one pane and stores nothing.
        let (link, protocol) = (h.app.link, h.app.protocol_minor);
        h.app.disconnected();
        (h.app.link, h.app.protocol_minor) = (link, protocol); // the same fake daemon again
        state(&mut h, &[1, 2], Some(&stored));
        assert_eq!(h.app.shown_layout(), None, "1.{minor}: after a reconnect too");
        let sent = h.sent();
        assert!(sent.iter().all(|m| !matches!(m, ClientMessage::SaveLayout { .. })), "{sent:?}");
        // The window's own edit is stored and shown.
        h.app.pane_action(Action::OpenInSplit(SessionId(2)));
        assert_eq!(h.sent(), [save(&stored)], "1.{minor}");
        assert_eq!(h.app.shown_layout(), Some(stored.clone()));
        let mut on = harness(minor);
        state(&mut on, &[1, 2], Some(&stored));
        assert_eq!(on.app.shown_layout(), Some(stored), "1.{minor}: on, the stored layout");
    }
}

/// `docs/09` §1: one pane has the focus, also once the session of the focused one is another
/// project's; the window keeps the project it shows.
#[test]
fn a_pane_has_the_focus_after_the_focused_session_moved_away() {
    for (minor, moved) in MINORS.into_iter().flat_map(|minor| [(minor, 1), (minor, 2)]) {
        let mut h = started(minor, &[1, 2]);
        h.daemon(&[project(OTHER, "other"), session(5, OTHER)]);
        h.daemon(&[echo(&tree(1, 2, Axis::Horizontal))]);
        h.app.focus(SessionId(moved));
        // As the daemon tells it: the layout without the session, then its move.
        let (stays, to) = (3 - moved, ProjectId(Uuid::from_u128(OTHER)));
        h.daemon(&[echo(&pane(stays))]);
        let event =
            ProjectEvent::SessionMoved { session_id: SessionId(moved), project_id: to, index: 1 };
        h.daemon(&[DaemonMessage::ProjectEvent(event)]);
        assert_eq!((h.app.shown, h.app.focused), (Some(id()), Some(SessionId(stays))), "1.{minor}");
        assert_eq!(h.app.shown_layout(), Some(pane(stays)));
        // The last one: the project stays with none, as when it is closed.
        let event =
            ProjectEvent::SessionMoved { session_id: SessionId(stays), project_id: to, index: 1 };
        h.daemon(&[DaemonMessage::ProjectEvent(event)]);
        assert_eq!((h.app.shown, h.app.focused), (Some(id()), None), "1.{minor}");
    }
}

/// *Hide pane* on the pane that a split was asked for, before the daemon answered.
#[test]
fn a_split_whose_pane_was_hidden_takes_no_other_pane() {
    for minor in MINORS {
        let mut h = started(minor, &[1, 2]);
        h.daemon(&[echo(&tree(1, 2, Axis::Horizontal))]);
        let split = Action::SplitPane { session: SessionId(1), axis: Axis::Vertical };
        assert_eq!(h.app.pane_action(split), None);
        h.app.focus(SessionId(2));
        assert_eq!(h.app.pane_action(Action::SaveLayout(pane(2))), None);
        h.daemon(&[session(3, PROJECT)]);
        let both = tree(2, 3, Axis::Vertical);
        assert_eq!(h.app.shown_layout(), Some(both), "1.{minor}");
    }
}
