use ferrum_proto::{
    Layout, List, ProjectChange, ProjectEvent, ProjectInfo, Rgb as ProtoRgb, SessionInfo,
    SessionKind, Text, Uuid,
};

use super::*;

const PROJECT: ProjectId = ProjectId(Uuid::from_u128(5));

/// An OSC 7 report of an absolute directory with a space, and its path, on this OS.
#[cfg(unix)]
const CWD_URI: &str = "file://host/tmp/x%20y";
#[cfg(unix)]
const CWD: &str = "/tmp/x y";
#[cfg(windows)]
const CWD_URI: &str = "file://host/C:/tmp/x%20y";
#[cfg(windows)]
const CWD: &str = "C:/tmp/x y";

fn naming(program_title: ProgramTitle) -> Naming {
    Naming { profile: "zsh".into(), program_title }
}

fn project(sessions: &[u64]) -> DaemonMessage {
    DaemonMessage::ProjectEvent(ProjectEvent::Created(ProjectInfo {
        project_id: PROJECT,
        name: Text::new("work"),
        color: ProtoRgb { r: 1, g: 2, b: 3 },
        icon: None,
        roots: List::new(vec![Text::new("/home/me/work")]).unwrap(),
        sessions: List::new(sessions.iter().map(|id| SessionId(*id)).collect()).unwrap(),
        layout: Layout::default(),
    }))
}

fn session(id: u64, name: Option<&str>, title: &str) -> DaemonMessage {
    DaemonMessage::SessionEvent {
        session_id: SessionId(id),
        event: SessionEvent::Created(SessionInfo {
            project_id: PROJECT,
            kind: SessionKind::Terminal,
            name: name.map(Text::new),
            title: Text::new(title),
            status: SessionStatus::Running,
        }),
    }
}

fn event(id: u64, event: SessionEvent) -> DaemonMessage {
    DaemonMessage::SessionEvent { session_id: SessionId(id), event }
}

#[test]
fn the_state_after_welcome_builds_the_model() {
    let mut state = ClientState::new(naming(ProgramTitle::Use));
    for message in
        [project(&[1]), session(1, None, ""), session(2, Some("api"), "vim"), DaemonMessage::Synced]
    {
        state.apply(&message);
    }
    assert!(state.is_synced);
    assert_eq!(state.first_project(), Some(PROJECT));
    assert_eq!(state.sessions_of(PROJECT), [SessionId(1), SessionId(2)]);
    let model = state.model(
        (Some(PROJECT), Some(SessionId(2))),
        Extras { branch: Some("main".into()), memory: Some(7), refused: None },
    );
    let names: Vec<_> = model.projects[0].sessions.iter().map(|s| s.name.as_str()).collect();
    assert_eq!(names, ["zsh · work", "api"], "the profile and the root's name, the user's name");
    assert_eq!(model.status.session_count, 2);
    assert_eq!(model.status.branch.as_deref(), Some("main"));
    assert!(model.is_connected);
}

#[test]
fn session_events_update_names_states_and_cwd() {
    let mut state = ClientState::new(naming(ProgramTitle::Use));
    for message in [
        project(&[]),
        session(1, None, ""),
        event(1, SessionEvent::Title(Text::new("htop"))),
        event(1, SessionEvent::CwdChanged(Text::new(CWD_URI))),
        event(1, SessionEvent::Bell),
    ] {
        state.apply(&message);
    }
    let model = state.model((Some(PROJECT), Some(SessionId(1))), Extras::default());
    let entry = &model.projects[0].sessions[0];
    assert_eq!((entry.name.as_str(), entry.state), ("htop", SessionState::Bell));
    assert_eq!(model.status.cwd.as_deref(), Some(CWD), "the path of the OSC 7 URI");
    assert_eq!(state.branch_dir(SessionId(1)), Some(CWD));
    state.mark_seen(SessionId(1));
    state.apply(&event(1, SessionEvent::Exited { code: Some(0) }));
    let model = state.model((Some(PROJECT), None), Extras::default());
    assert_eq!(model.projects[0].sessions[0].state, SessionState::Exited);
    state.apply(&DaemonMessage::ProjectEvent(ProjectEvent::Updated {
        project_id: PROJECT,
        change: ProjectChange::Rename(Text::new("renamed")),
    }));
    state.apply(&event(1, SessionEvent::Closed));
    let model = state.model((Some(PROJECT), None), Extras::default());
    assert_eq!(model.projects[0].name, "renamed");
    assert_eq!(model.projects[0].sessions.len(), 0);
    state.clear();
    assert!(!state.is_synced && state.first_project().is_none());
}

#[test]
fn program_titles_name_sessions_only_when_the_setting_allows() {
    let mut state = ClientState::new(naming(ProgramTitle::Ignore));
    for message in [project(&[]), session(1, None, "vim"), DaemonMessage::Synced] {
        state.apply(&message);
    }
    let model = state.model((Some(PROJECT), None), Extras::default());
    assert_eq!(model.projects[0].sessions[0].name, "zsh · work", "docs/09 §2: the title is off");
    state.clear();
    state.apply(&project(&[]));
    state.apply(&session(2, None, ""));
    let model = state.model((Some(PROJECT), None), Extras::default());
    assert_eq!(model.projects[0].sessions[0].name, "zsh · work", "clearing keeps the naming");
}
