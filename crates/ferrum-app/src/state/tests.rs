use ferrum_proto::{
    Layout, List, ProjectChange, ProjectEvent, ProjectInfo, Rgb as ProtoRgb, SessionInfo,
    SessionKind, Text, Uuid,
};

use ferrum_ui::model::SessionChips;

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
    assert_eq!(state.project_ids().next(), Some(PROJECT));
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
    assert_eq!(state.branch_dir(SessionId(1)), Some(Path::new(CWD)));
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
    assert!(!state.is_synced && state.project_ids().next().is_none());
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

#[test]
fn branch_entries_follow_the_live_sessions_and_stay_bounded() {
    let mut state = ClientState::new(naming(ProgramTitle::Use));
    state.apply(&project(&[]));
    state.apply(&session(1, None, ""));
    for n in 0..1_000 {
        let uri = if cfg!(windows) {
            format!("file://host/C:/d{n}")
        } else {
            format!("file://host/d{n}")
        };
        state.apply(&event(1, SessionEvent::CwdChanged(Text::new(uri))));
        let asked = state.branch_dirs_to_read();
        state.set_branches(asked.into_iter().map(|dir| (dir, Some("main".to_owned()))).collect());
        assert!(state.branch_entries() <= 2, "the session's directory and the project's root");
    }
    state.apply(&event(1, SessionEvent::Closed));
    let _none = state.branch_dirs_to_read();
    // The fixture's root `/home/me/work` is absolute (kept) on Unix only.
    let root = usize::from(Path::new("/home/me/work").is_absolute());
    assert_eq!(state.branch_entries(), root, "a closed session's directory goes; the root stays");
    for id in 2..(2 + chips::MAX_BRANCH_DIRS as u64 + 50) {
        state.apply(&session(id, None, ""));
        let uri = if cfg!(windows) {
            format!("file://host/C:/s{id}")
        } else {
            format!("file://host/s{id}")
        };
        state.apply(&event(id, SessionEvent::CwdChanged(Text::new(uri))));
    }
    assert!(state.branch_dirs_to_read().len() <= chips::MAX_BRANCH_DIRS, "capped");
    assert!(state.branch_entries() <= chips::MAX_BRANCH_DIRS);
}

#[cfg(unix)]
#[test]
fn a_cwd_that_is_not_utf8_keeps_its_bytes_for_branches_and_roots() {
    use std::os::unix::ffi::OsStrExt as _;
    let mut state = ClientState::new(naming(ProgramTitle::Use));
    state.apply(&project(&[]));
    state.apply(&session(1, None, ""));
    state.apply(&event(1, SessionEvent::CwdChanged(Text::new("file://host/w/%FF"))));
    let raw = Path::new(std::ffi::OsStr::from_bytes(b"/w/\xff"));
    assert_eq!(state.cwd_of(SessionId(1)), Some(raw), "the OS path, not U+FFFD");
    assert!(state.branch_dirs_to_read().iter().any(|dir| dir == raw), "its branch is read there");
}

/// Rows and damage, the messages of every keystroke's echo, allocate nothing on the chips' path
/// with sessions present (`docs/03` §3 rule 8). `dhat` counts every thread, so this measures only
/// where each test has its own process (nextest, as `cargo xtask check` and CI run it).
#[test]
fn rows_and_damage_allocate_nothing_on_the_chips_path() {
    if std::env::var_os("NEXTEST_RUN_ID").is_none() {
        return; // `cargo test` runs tests on parallel threads: the count would include theirs
    }
    let mut state = ClientState::new(naming(ProgramTitle::Use));
    state.apply(&project(&[]));
    for id in 1..=4 {
        state.apply(&session(id, None, "title"));
        state.apply(&event(id, SessionEvent::CwdChanged(Text::new(CWD_URI))));
    }
    let _asked = state.branch_dirs_to_read();
    let rows = DaemonMessage::Rows {
        session_id: SessionId(1),
        region: ferrum_proto::RowRegion::Screen,
        rows: ferrum_proto::RowBlock::default(),
    };
    let cursor = ferrum_proto::Cursor {
        col: 0,
        row: 0,
        shape: ferrum_proto::CursorShape::Block,
        is_blinking: false,
        is_visible: true,
    };
    let damage = DaemonMessage::Damage(ferrum_proto::Damage {
        session_id: SessionId(1),
        rows: ferrum_proto::RowBlock::default(),
        cursor,
        scroll_delta: 0,
        modes: None,
        has_more: false,
    });
    let _profiler = dhat::Profiler::builder().testing().build();
    let before = dhat::HeapStats::get().total_blocks;
    for _ in 0..100 {
        for message in [&rows, &damage] {
            state.apply(message);
            if changes_dirs(message) {
                let _asked = state.branch_dirs_to_read();
            }
        }
    }
    let blocks = dhat::HeapStats::get().total_blocks - before;
    assert_eq!(blocks, 0, "{blocks} allocations over 200 rows and damage messages");
}

/// The first session's entry in the model.
fn first(state: &ClientState) -> ferrum_ui::model::SessionEntry {
    state.model((Some(PROJECT), None), Extras::default()).projects[0].sessions[0].clone()
}

#[test]
fn what_a_program_does_shows_until_it_ends_and_a_restart_begins_anew() {
    let mut state = ClientState::new(naming(ProgramTitle::Use));
    let progress = |state, value: u8| {
        let value = Percent::try_from(value).unwrap();
        event(1, SessionEvent::Progress { state, value })
    };
    for message in [
        project(&[]),
        session(1, None, ""),
        event(1, SessionEvent::CwdChanged(Text::new(CWD_URI))),
        event(1, SessionEvent::Command { is_running: true }),
        progress(ProgressState::Normal, 42),
    ] {
        state.apply(&message);
    }
    let chips = first(&state).chips;
    assert_eq!((chips.is_busy, chips.progress), (true, Some(42)));
    state.apply(&progress(ProgressState::Indeterminate, 42));
    assert_eq!(first(&state).chips.progress, None, "it has no number");
    for state_shown in [ProgressState::Error, ProgressState::Warning] {
        state.apply(&progress(ProgressState::Remove, 0));
        assert_eq!(first(&state).chips.progress, None);
        state.apply(&progress(state_shown, 50));
        assert_eq!(first(&state).chips.progress, Some(50), "{state_shown:?}");
    }
    state.apply(&event(1, SessionEvent::Killed));
    // What it printed last can come after its end.
    state.apply(&event(1, SessionEvent::Command { is_running: true }));
    state.apply(&progress(ProgressState::Normal, 42));
    let entry = first(&state);
    assert_eq!((entry.state, entry.chips), (SessionState::Killed, SessionChips::default()));
    assert_eq!(state.running_count(), 0);
    state.apply(&session(1, None, ""));
    assert_eq!(first(&state).state, SessionState::Running);
    assert_eq!(state.cwd_of(SessionId(1)), Some(Path::new(CWD)), "not repeated by the daemon");
}

#[test]
fn a_start_that_failed_is_kept_and_its_profile_names_the_session() {
    let mut state = ClientState::new(naming(ProgramTitle::Use));
    let failed = SessionEvent::StartFailed {
        reason: Text::new("not found"),
        command: Text::new("fihs"),
        profile: Some(Text::new("Fish")),
    };
    for message in [project(&[]), session(1, None, ""), event(1, failed)] {
        state.apply(&message);
    }
    let entry = first(&state);
    let failure = StartFailure { reason: "not found".into(), command: "fihs".into() };
    assert_eq!(entry.details.start_failure, Some(failure));
    assert_eq!(entry.name, "Fish · work", "`docs/09` §2: the session's own profile");
    state.apply(&session(1, None, ""));
    assert_eq!(first(&state).details.start_failure, None);
}

/// `docs/09` §2: the profile it started with names it, whatever the default is by now.
#[test]
fn another_default_profile_renames_no_session() {
    let mut state = ClientState::new(naming(ProgramTitle::Use));
    let started = |profile: Option<&str>| SessionEvent::Started {
        pid: 7,
        started_at: 1,
        profile: profile.map(Text::new),
    };
    for message in [project(&[]), session(1, None, ""), event(1, started(Some("zsh")))] {
        state.apply(&message);
    }
    state.set_naming(Naming { profile: "mine".into(), program_title: ProgramTitle::Use });
    let entry = first(&state);
    assert_eq!((entry.name.as_str(), entry.details.process), ("zsh · work", Some((7, 1))));
    let exited = event(1, SessionEvent::Exited { code: Some(0) });
    for message in [exited, event(1, started(Some("zsh")))] {
        state.apply(&message);
        let entry = first(&state);
        assert_eq!((entry.name.as_str(), entry.details.process), ("zsh · work", None), "over");
    }
}
