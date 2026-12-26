//! The window's project logic against a fake daemon through the real IPC thread: what a
//! request shows (`Answered`, A-03), that closing sessions starts none (`FR-PROJ-007`), the one
//! folder picker and its tokens, and a protocol 1.2 daemon: the sidebar's menu disables what it
//! cannot do, quick terminals share one *Scratch* project, and nothing is sent it cannot read.

use std::sync::mpsc::{Receiver, channel};
use std::sync::{Arc, Mutex};

use ferrum_config::{Keybindings, Settings, WindowState};
use ferrum_platform::Dirs;
use ferrum_proto::{
    DaemonMessage, Layout, List, PROTOCOL_VERSION, ProjectInfo, ProtocolVersion, SessionInfo,
    SessionKind, SessionStatus, Uuid, split_frame,
};
use ferrum_testkit::temp::TempDir;
use ferrum_ui::edit::{DraftSession, PickPurpose};
use ferrum_ui::input::{Key, KeyEvent, Modifiers, NamedKey};
use ferrum_ui::layout::{Platform, TitlebarStyle};
use ferrum_ui::model::{Model, ProjectEntry};
use ferrum_ui::{Keymap, Theme, UiEvent, WindowStyle, WindowView};

use super::actions::new_project;
use super::*;
use crate::app::set_aside::Backup;
use crate::app::settings::Places;
use crate::app::startup::Startup;
use crate::app::{App, UserEvent};
use crate::ipc::fakes::{Channel, DEADLINE, FakeConnector, FakePicker, FakeWire};
use crate::ipc::{Ipc, MeterSetting};
use crate::state::Naming;
use ferrum_ui::Action;
use ferrum_ui::edit::{DraftArrangement, ProjectDraft, ProjectEdit};

mod settings;
mod transfer;
mod updates;

const MARK: u128 = u128::MAX;

/// An app connected to a fake daemon that welcomed it with protocol 1.`minor`; the folder
/// pickers started are recorded.
struct Harness {
    app: App,
    wire: Arc<FakeWire>,
    events: Receiver<UserEvent>,
    seen: usize,
    /// Marker frames sent so far.
    marks: u128,
    started: Arc<Mutex<Vec<(u64, crate::pick::Task)>>>,
    /// The clipboard the IPC thread reads and writes.
    clipboard: crate::ipc::fakes::FakeClipboard,
    /// The per-user directories.
    dir: TempDir,
}

fn harness(minor: u16) -> Harness {
    harness_with(minor, Settings::default())
}

/// [`harness`] with `settings`.
fn harness_with(minor: u16, settings: Settings) -> Harness {
    harness_of(minor, settings, |_| Vec::new())
}

/// [`harness_with`], the files that `set_aside` makes in the test's directory set aside at start.
fn harness_of(
    minor: u16,
    settings: Settings,
    set_aside: impl FnOnce(&Path) -> Vec<Backup>,
) -> Harness {
    let wire = Arc::new(FakeWire::default());
    let version = ProtocolVersion { minor, ..PROTOCOL_VERSION };
    wire.push(&DaemonMessage::Welcome { protocol_version: version });
    let (sender, events) = channel();
    let connector = FakeConnector { wires: Arc::new(Mutex::new([Arc::clone(&wire)].into())) };
    let picker = FakePicker::default();
    let started = Arc::clone(&picker.started);
    let clipboard = crate::ipc::fakes::FakeClipboard::default();
    let boxes: crate::ipc::Services =
        (Box::new(connector), Box::new(picker), Box::new(clipboard.clone()));
    let ipc = Ipc::start(boxes, MeterSetting::Off, Channel(Mutex::new(sender))).unwrap();
    let dir = TempDir::new("app").unwrap();
    let part = |name: &str| dir.join(name);
    let (config, data) = (part("config"), part("data"));
    let dirs = Dirs { config, data, state: part("state"), runtime: part("runtime") };
    let startup = Startup {
        options: crate::Options::default(),
        settings,
        keybindings: Keybindings::default(),
        window_state: WindowState::default(),
        naming: Naming::default(),
        script: None,
        desk: super::super::startup::Desk {
            places: Places::of(&dirs),
            default_shell: "/bin/sh".into(),
            host: "test".into(),
            next_check: std::time::SystemTime::now(),
        },
        theme: ferrum_ui::builtin_theme(ferrum_config::DEFAULT_THEME),
        set_aside: set_aside(dir.path()),
    };
    let mut app = App::new(startup, ipc).unwrap();
    for _ in 0..2 {
        match events.recv_timeout(DEADLINE).unwrap() {
            UserEvent::Connected { daemon_pid, link } => {
                (app.daemon_pid, app.link) = (Some(daemon_pid), Some(link));
            }
            UserEvent::Daemon(message) => app.daemon_message(&message),
            _ => {}
        }
    }
    assert_eq!(app.protocol_minor, Some(minor));
    let seen = wire.written_until(&[]).len();
    Harness { app, wire, events, seen, marks: 0, started, clipboard, dir }
}

impl Harness {
    /// The messages the app sent since the last call (a marker frame, unique per call, proves
    /// they all arrived).
    fn sent(&mut self) -> Vec<ClientMessage> {
        self.marks += 1;
        let project_id = ProjectId(Uuid::from_u128(MARK - self.marks));
        let mark = ClientMessage::RemoveProject { project_id };
        self.app.send(&mark);
        let mut marker = Vec::new();
        ferrum_proto::encode_frame(&mark, &mut marker).unwrap();
        let written = self.wire.written_until(&marker);
        let mut rest = written.get(self.seen..).unwrap();
        self.seen = written.len();
        let mut messages = Vec::new();
        while let Some(frame) = split_frame(rest).unwrap() {
            messages.push(ferrum_proto::decode_message::<ClientMessage>(frame.payload).unwrap());
            rest = rest.get(frame.consumed..).unwrap();
        }
        assert_eq!(messages.pop(), Some(mark));
        messages
    }

    /// Runs a project action, which the window's project logic takes.
    fn act(&mut self, action: Action) {
        assert_eq!(self.app.project_action(action), None);
    }

    fn daemon(&mut self, messages: &[DaemonMessage]) {
        for message in messages {
            self.app.daemon_message(message);
        }
    }
}

fn project(id: u128, name: &str) -> DaemonMessage {
    DaemonMessage::ProjectEvent(ProjectEvent::Created(ProjectInfo {
        project_id: ProjectId(Uuid::from_u128(id)),
        name: Text::new(name),
        color: Rgb { r: 1, g: 2, b: 3 },
        icon: None,
        roots: List::new(vec![Text::new("/w")]).unwrap(),
        sessions: List::default(),
        layout: Layout::default(),
    }))
}

fn session(id: u64, project: u128) -> DaemonMessage {
    DaemonMessage::SessionEvent {
        session_id: SessionId(id),
        event: SessionEvent::Created(SessionInfo {
            project_id: ProjectId(Uuid::from_u128(project)),
            kind: SessionKind::Terminal,
            name: None,
            title: Text::new(""),
            status: SessionStatus::Running,
        }),
    }
}

fn closed(id: u64) -> DaemonMessage {
    DaemonMessage::SessionEvent { session_id: SessionId(id), event: SessionEvent::Closed }
}

#[test]
fn closing_every_session_starts_none() {
    let mut h = harness(PROJECTS_MINOR);
    h.daemon(&[project(1, "work"), session(1, 1), DaemonMessage::Synced]);
    assert_eq!(h.app.focused, Some(SessionId(1)));
    let _earlier = h.sent();
    let id = ProjectId(Uuid::from_u128(1));
    h.act(Action::EditProject(id, ProjectEdit::CloseAllSessions));
    h.daemon(&[closed(1)]);
    assert_eq!(
        h.sent(),
        [ClientMessage::CloseSession { session_id: SessionId(1) }],
        "no OpenProject, no CreateSession"
    );
    assert_eq!((h.app.shown, h.app.focused), (Some(id), None), "the project stays shown, empty");
}

#[test]
fn at_startup_a_project_opens_only_when_no_session_was_ever_started() {
    let mut h = harness(PROJECTS_MINOR);
    h.daemon(&[project(1, "work"), DaemonMessage::Synced]);
    let id = ProjectId(Uuid::from_u128(1));
    assert_eq!(h.sent(), [ClientMessage::OpenProject { project_id: id, request: 1 }]);
    h.daemon(&[DaemonMessage::Answered { request: 1, session: None }, project(2, "other")]);
    assert!(h.sent().is_empty(), "a refused open is not retried");
}

#[test]
fn a_quick_terminal_from_the_empty_state_starts_one_session() {
    let mut h = harness(PROJECTS_MINOR);
    h.daemon(&[DaemonMessage::Synced]);
    h.act(Action::QuickTerminal);
    h.daemon(&[project(2, "Scratch"), session(7, 2)]);
    h.daemon(&[DaemonMessage::Answered { request: 1, session: Some(SessionId(7)) }]);
    let sent = h.sent();
    assert!(matches!(&sent[..], [ClientMessage::QuickTerminal { request: 1, .. }]), "{sent:?}");
    assert_eq!(h.app.focused, Some(SessionId(7)));
}

#[test]
fn a_request_shows_its_own_session_only() {
    let mut h = harness(PROJECTS_MINOR);
    h.daemon(&[project(1, "work"), session(1, 1), DaemonMessage::Synced]);
    let _earlier = h.sent();
    h.act(Action::QuickTerminal);
    assert!(matches!(&h.sent()[..], [ClientMessage::QuickTerminal { request: 1, .. }]));
    h.daemon(&[project(2, "Scratch"), session(7, 2)]);
    assert_eq!(
        h.app.focused,
        Some(SessionId(1)),
        "another client's session does not steal the window"
    );
    h.daemon(&[DaemonMessage::Answered { request: 0, session: Some(SessionId(7)) }]);
    assert_eq!(h.app.focused, Some(SessionId(1)), "a stale answer is ignored");
    h.daemon(&[session(8, 2), DaemonMessage::Answered { request: 1, session: Some(SessionId(8)) }]);
    assert_eq!(h.app.focused, Some(SessionId(8)), "the answer names the session to show");
    assert_eq!(h.app.shown, Some(ProjectId(Uuid::from_u128(2))));
    let id = ProjectId(Uuid::from_u128(1));
    h.act(Action::EditProject(id, ProjectEdit::DuplicateLayout("copy".into())));
    h.daemon(&[DaemonMessage::Answered { request: 2, session: None }, session(9, 1)]);
    assert_eq!(h.app.focused, Some(SessionId(8)), "a refused request waits for nothing more");
}

/// `FR-SESS-006`.
#[test]
fn an_ended_session_restarts() {
    let mut h = harness(PROTOCOL_VERSION.minor);
    h.daemon(&[project(1, "work"), session(1, 1), DaemonMessage::Synced]);
    let _earlier = h.sent();
    h.act(Action::RestartSession(SessionId(1)));
    assert_eq!(h.sent(), [ClientMessage::Restart { session_id: SessionId(1) }]);
}

#[test]
fn a_new_session_gets_the_focus() {
    let mut h = harness(PROTOCOL_VERSION.minor);
    h.daemon(&[project(1, "work"), session(1, 1), DaemonMessage::Synced]);
    let _earlier = h.sent();
    assert_eq!(h.app.dispatch(Action::Command(ferrum_ui::Command::NewSession)), None);
    let sent = h.sent();
    assert!(matches!(&sent[..], [ClientMessage::CreateSession { root: 0, .. }]), "{sent:?}");
    h.daemon(&[session(2, 1)]);
    assert_eq!(h.app.focused, Some(SessionId(2)));
}

#[test]
fn one_folder_picker_at_a_time_with_unique_tokens() {
    let mut h = harness(PROJECTS_MINOR);
    h.act(Action::PickFolders(PickPurpose::Folders(ferrum_ui::InputId::default())));
    h.act(Action::PickFolders(PickPurpose::Folders(ferrum_ui::InputId::default())));
    assert_eq!(h.app.pending.pick.map(|(token, _)| token), Some(1), "the second is refused");
    h.app.picked(1, crate::pick::Picked::Failed);
    assert_eq!(h.app.pending.pick, None, "a failed helper is forgotten");
    h.act(Action::PickFolders(PickPurpose::Folders(ferrum_ui::InputId::default())));
    h.app.disconnected();
    assert_eq!(
        h.app.pending.pick.map(|(token, _)| token),
        Some(2),
        "kept until its helper is ended"
    );
    let started = h.started.lock().unwrap().clone();
    assert!(started.windows(2).all(|w| w[0].0 < w[1].0), "tokens grow: {started:?}");
}

/// Another window gave the project a root while the dialog was open: it stays.
#[test]
fn added_directories_go_after_the_roots_the_project_has_now() {
    let mut h = harness(PROJECTS_MINOR);
    h.daemon(&[project(1, "work"), DaemonMessage::Synced]);
    let project_id = ProjectId(Uuid::from_u128(1));
    let roots = |paths: &[&str]| {
        let texts = paths.iter().map(|path| Text::new(*path)).collect();
        ProjectChange::SetRoots(List::new(texts).unwrap())
    };
    let change = roots(&["/a", "/b"]);
    h.daemon(&[DaemonMessage::ProjectEvent(ProjectEvent::Updated { project_id, change })]);
    let _earlier = h.sent();
    let added = ProjectEdit::AddRoots(vec!["/b".into(), "/c".into()]);
    h.act(Action::EditProject(project_id, added));
    let change = roots(&["/a", "/b", "/c"]);
    assert_eq!(h.sent(), [ClientMessage::UpdateProject { project_id, change }]);
}

use ferrum_ui::strings;

#[test]
fn a_draft_becomes_a_new_project() {
    let draft = ProjectDraft {
        name: "Shop".into(),
        roots: vec!["/w/front".into(), "/w/back".into()],
        color: ferrum_render::Rgb::new(0x22, 0x88, 0xCC),
        icon: Some("λ".into()),
        recipe: vec![DraftSession {
            name: "web".into(),
            profile: String::new(),
            root: 1,
            command: "npm start".into(),
        }],
        arrangement: DraftArrangement::SideBySide,
    };
    let spec = new_project(&draft, 4).unwrap();
    assert_eq!((spec.request, spec.color), (4, Rgb { r: 0x22, g: 0x88, b: 0xCC }));
    let recipe = spec.recipe.unwrap();
    let entry = &recipe.sessions.as_slice()[0];
    assert_eq!((entry.profile.clone(), entry.root), (None, 1), "an empty profile is the default");
    assert!(
        new_project(&ProjectDraft { recipe: Vec::new(), ..draft.clone() }, 5)
            .unwrap()
            .recipe
            .is_none()
    );
    #[cfg(unix)]
    {
        use std::os::unix::ffi::OsStrExt as _;
        let odd = std::path::PathBuf::from(std::ffi::OsStr::from_bytes(b"/w/\xff"));
        assert!(
            new_project(&ProjectDraft { roots: vec![odd], ..draft }, 6).is_none(),
            "never lossy"
        );
    }
}

#[test]
fn a_session_works_in_the_deepest_root_holding_its_cwd() {
    let roots = ["/w".to_owned(), "/w/api".to_owned(), "/x".to_owned()];
    assert_eq!(root_index(&roots, Path::new("/w/api/src")), Some(1));
    assert_eq!(root_index(&roots, Path::new("/w/web")), Some(0));
    assert_eq!(root_index(&roots, Path::new("/elsewhere")), None);
}

mod animate;
mod arriving;
mod branches;
mod clipboard;
mod frames;
mod joins;
mod limits;
#[cfg(target_os = "macos")]
mod menus;
mod older;
mod pacing;
mod panes;
mod search;
mod seen;
mod windows;
