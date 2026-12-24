//! Exports and imports between two "computers": temporary homes, each with a real daemon in this
//! process whose sessions echo (`ferrum_daemon::echo_pty`). `AC-DATA-01` end to end, merge and
//! replace, directories that are elsewhere, archives that are not usable, and everything that
//! stops an import half-way: nothing of the user's may change then.

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::SystemTime;

use ferrum_config::swap::Swap;
use ferrum_config::{
    DaemonExitGraceSecs, FontSize, KEYBINDINGS_FILE, KEYBINDINGS_SCHEMA, Keybindings, THEMES_DIR,
};
use ferrum_daemon::echo_pty::EchoBackend;
use ferrum_daemon::{ClipSweep, Daemon, DaemonConfig, Ports, SpillFactory, SystemClock};
use ferrum_project::transfer::{
    DATA_PART, HISTORY_DIR, ImportMode, Part, Preview, RootMove, remap,
};
use ferrum_project::{PROJECT_SCHEMA, PROJECTS_DIR, ProjectParts};
use ferrum_proto::{
    Arrangement, Axis, ClientMessage, DaemonMessage, Layout, LayoutNode, List, NewProject,
    PerMille, ProjectId, RecipeEntry, RecipeSpec, Rgb, RowBlock, SessionId, SessionKind,
    StageScope, Text, Viewport,
};
use ferrum_pty::{PtyBackend, PtyError, PtySession, SpawnSpec};
use ferrum_testkit::temp::TempDir;

use super::link::Link;
use super::*;

mod crashes;
mod edits;
#[cfg(unix)]
mod ends;
mod merging;
mod refused;

const ALL: [Part; 4] = [Part::Settings, Part::Themes, Part::Projects, Part::Scrollback];
const THEME: &str = include_str!("../../../../assets/themes/ferrum-dark.toml");
const BINDINGS: &str =
    "schema_version = 1\n[[bindings]]\naction = \"new_session\"\nkeys = \"Ctrl+Alt+T\"\n";

/// A computer: the per-user directories below a temporary one (short names: a socket path holds
/// about 100 bytes).
struct Home {
    root: TempDir,
    dirs: Dirs,
}

impl Home {
    fn new(label: &str) -> Self {
        let root = TempDir::new(label).unwrap();
        let dirs = Dirs {
            config: root.join("config"),
            data: root.join("data"),
            state: root.join("state"),
            runtime: root.join("r"),
        };
        ferrum_platform::prepare_private_dir(&dirs.runtime).unwrap();
        Self { root, dirs }
    }

    /// A directory for a project.
    fn work(&self, name: &str) -> String {
        let dir = self.root.join(name);
        fs::create_dir_all(&dir).unwrap();
        dir.to_str().unwrap().to_owned()
    }

    fn write_config(&self, name: &str, text: &str) {
        write(&self.dirs.config.join(name), text);
    }

    fn write_settings(&self, font_size: f32) {
        let mut settings = Settings::default();
        settings.appearance.font_size = FontSize::new(font_size).unwrap();
        settings.save(&self.dirs.config.join(SETTINGS_FILE)).unwrap();
    }

    fn settings(&self) -> Settings {
        let path = self.dirs.config.join(SETTINGS_FILE);
        ferrum_config::store::load(&path, &SETTINGS_SCHEMA).unwrap().value
    }

    fn keybindings(&self) -> Keybindings {
        let path = self.dirs.config.join(KEYBINDINGS_FILE);
        ferrum_config::store::load(&path, &KEYBINDINGS_SCHEMA).unwrap().value
    }

    /// The projects on disk by name, their sessions numbered from 1 as they come, layout
    /// included: a session has another number on every computer.
    fn projects(&self) -> BTreeMap<String, ProjectParts> {
        let mut projects = BTreeMap::new();
        for entry in fs::read_dir(self.dirs.data.join(PROJECTS_DIR)).unwrap() {
            let mut text = fs::read_to_string(entry.unwrap().path()).unwrap();
            let (parts, _) = parse::<ProjectParts>(&text, &PROJECT_SCHEMA).unwrap();
            let keys: Vec<u64> = parts.sessions.iter().map(|session| session.key.0).collect();
            for (index, key) in keys.iter().enumerate() {
                for field in ["key", "session"] {
                    text = text
                        .replace(&format!("{field} = {key}\n"), &format!("{field} = 9{index}\n"));
                }
            }
            let (parts, _) = parse::<ProjectParts>(&text, &PROJECT_SCHEMA).unwrap();
            projects.insert(parts.name.clone(), parts);
        }
        projects
    }

    /// Every file below the config and data directories with its bytes, the locks aside.
    fn everything(&self) -> BTreeMap<std::path::PathBuf, Vec<u8>> {
        let mut found = BTreeMap::new();
        let mut dirs = vec![self.dirs.config.clone(), self.dirs.data.clone()];
        while let Some(dir) = dirs.pop() {
            for entry in fs::read_dir(dir).into_iter().flatten() {
                let path = entry.unwrap().path();
                if path.is_dir() {
                    dirs.push(path);
                } else if path.extension().is_none_or(|extension| extension != "lock") {
                    found.insert(path.clone(), fs::read(&path).unwrap());
                }
            }
        }
        found
    }

    fn start(&self) -> Running {
        self.start_with(Spawned::default())
    }

    fn start_with(&self, spawned: Spawned) -> Running {
        let daemon = self.daemon(spawned);
        let thread = std::thread::spawn(move || daemon.run().unwrap());
        let link = Link::open(&self.dirs.runtime).unwrap();
        Running { link, thread, sessions: Vec::new() }
    }

    /// The daemon of this computer as it starts, not serving yet.
    fn daemon(&self, spawned: Spawned) -> Daemon {
        let mut settings = Settings::default();
        settings.performance.daemon_exit_grace_secs = DaemonExitGraceSecs::new(1).unwrap();
        let config = DaemonConfig {
            set_aside: Vec::new(),
            data_dir: self.dirs.data.clone(),
            runtime_dir: self.dirs.runtime.clone(),
            nonce: ferrum_platform::instance::write_nonce(&self.dirs.runtime).unwrap(),
            default_shell: ferrum_platform::default_shell(),
            settings,
            settings_file: self.dirs.config.join(SETTINGS_FILE),
        };
        let listener = ferrum_platform::ipc::listen(&self.dirs.runtime).unwrap();
        let ports = Ports {
            pty: Box::new(spawned),
            exits: ferrum_pty::native_exit_watch().unwrap(),
            listener,
            spill: Box::new(NoSpill),
            memory: Box::new(ferrum_platform::memory::SystemMemory),
            clips: Arc::new(NoClips),
            clock: Box::new(SystemClock),
            timer: ferrum_platform::wake_timer::wake_timer().unwrap(),
        };
        Daemon::new(config, ports).unwrap()
    }

    fn do_job(&self, job: &TransferJob) -> TransferOutcome {
        // Through the pipe's form, as the real helper gets and gives it.
        let job = decode_job(&encode_job(job).unwrap()).unwrap();
        decode_outcome(&encode_outcome(&perform(&self.dirs, job)).unwrap()).unwrap()
    }

    fn export(&self, parts: &[Part]) -> std::path::PathBuf {
        let path = self.root.join("all.ferrum");
        let job = TransferJob::Export { id: 1, path: path.clone(), parts: parts.to_vec() };
        let outcome = self.do_job(&job);
        assert!(matches!(outcome, TransferOutcome::Exported { files: 1.. }), "{outcome:?}");
        assert!(!staging_dir(&self.dirs.data, 1).exists());
        path
    }

    fn open(&self, id: u64, path: &Path) -> TransferOutcome {
        self.do_job(&TransferJob::Open { id, path: path.to_path_buf() })
    }

    fn opened(&self, id: u64, path: &Path) -> Preview {
        match self.open(id, path) {
            TransferOutcome::Opened(preview) => preview,
            other => panic!("not opened: {other:?}"),
        }
    }

    fn import(&self, id: u64, mode: ImportMode, roots: &[RootMove]) -> TransferOutcome {
        self.do_job(&TransferJob::Import { id, mode, roots: roots.to_vec() })
    }
}

fn write(path: &Path, text: &str) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, text).unwrap();
}

/// The bytes of an archive of `files`.
fn packed(files: &[(&str, &str)]) -> Vec<u8> {
    let source = TempDir::new("t-p").unwrap();
    for (name, text) in files {
        write(&source.join(name), text);
    }
    let (config_dir, data_dir) = (source.join("config"), source.join("data"));
    let sources = ferrum_config::archive::ExportSources {
        config_dir: &config_dir,
        data_dir: &data_dir,
        scrollback_dir: None,
    };
    let mut bytes = Vec::new();
    let limits = ArchiveLimits::default();
    ferrum_config::archive::export_archive(&sources, &mut bytes, &limits).unwrap();
    bytes
}

/// The settings with this font size, as a file; a daemon that imports them ends soon too.
fn settings_text(font_size: f32) -> String {
    format!(
        "schema_version = 1\n[appearance]\nfont_size = {font_size:.1}\n\
         [performance]\ndaemon_exit_grace_secs = 1\n"
    )
}

/// Echoes, and keeps the programs asked for.
#[derive(Debug, Default, Clone)]
struct Spawned(Arc<Mutex<Vec<String>>>);

impl PtyBackend for Spawned {
    fn spawn(&self, spec: &SpawnSpec) -> Result<PtySession, PtyError> {
        self.0.lock().unwrap().push(spec.program.to_string_lossy().into_owned());
        EchoBackend.spawn(spec)
    }
}

struct NoSpill;

impl SpillFactory for NoSpill {
    fn create(&self, _session: u64, _cap: u64) -> Option<Box<dyn ferrum_scrollback::SpillStore>> {
        None
    }
}

struct NoClips;

impl ClipSweep for NoClips {
    fn sweep(&self, _now: SystemTime) -> Option<SystemTime> {
        None
    }
}

/// A home's daemon and a window connected to it.
struct Running {
    link: Link,
    thread: JoinHandle<()>,
    sessions: Vec<SessionId>,
}

impl Running {
    /// The messages up to the first one `found` takes something from.
    fn wait<T>(&mut self, mut found: impl FnMut(&DaemonMessage) -> Option<T>) -> T {
        loop {
            if let Some(value) = found(&self.link.next().unwrap()) {
                return value;
            }
        }
    }

    /// The next session started.
    fn session(&mut self) -> SessionId {
        let session = self.wait(|message| match message {
            DaemonMessage::SessionEvent {
                session_id,
                event: ferrum_proto::SessionEvent::Created(_),
            } => Some(*session_id),
            _ => None,
        });
        self.sessions.push(session);
        session
    }

    /// A project over `roots` with a recipe of one session, a second session and a split of both.
    fn project(&mut self, name: &str, roots: &[String]) -> ProjectId {
        let entry = RecipeEntry { name: Text::new("web"), profile: None, root: 0, command: None };
        let sessions = List::new(vec![entry]).unwrap();
        let project = NewProject {
            request: 1,
            name: Text::new(name),
            roots: List::new(roots.iter().map(Text::new).collect()).unwrap(),
            color: Rgb { r: 1, g: 2, b: 3 },
            icon: Some(Text::new("*")),
            recipe: Some(RecipeSpec { sessions, arrangement: Arrangement::Single }),
        };
        self.link.send(&ClientMessage::NewProject(project)).unwrap();
        let project_id = self.wait(|message| match message {
            DaemonMessage::ProjectEvent(ferrum_proto::ProjectEvent::Created(info)) => {
                Some(info.project_id)
            }
            _ => None,
        });
        let first = self.session();
        let kind = SessionKind::Terminal;
        self.link.send(&ClientMessage::CreateSession { project_id, kind, root: 0 }).unwrap();
        let second = self.session();
        let split =
            LayoutNode::Split { axis: Axis::Vertical, ratio: PerMille::try_from(300).unwrap() };
        let nodes = vec![split, LayoutNode::Pane(first), LayoutNode::Pane(second)];
        let layout = Layout(List::new(nodes).unwrap());
        self.link.send(&ClientMessage::SaveLayout { project_id, layout }).unwrap();
        self.link
            .send(&ClientMessage::RenameSession { session_id: second, name: Text::new("api") })
            .unwrap();
        project_id
    }

    /// Shows `session` until its rows hold `wanted`.
    fn wait_text(&mut self, session: SessionId, wanted: &str) {
        let viewport = Viewport { cols: 80, rows: 24 };
        self.link
            .send(&ClientMessage::Attach {
                session_id: session,
                viewport,
                want_scrollback_rows: 100,
            })
            .unwrap();
        self.wait(|message| {
            let rows = match message {
                DaemonMessage::Snapshot(snapshot) => &snapshot.rows,
                DaemonMessage::Rows { rows, .. } => rows,
                DaemonMessage::Damage(damage) => &damage.rows,
                _ => return None,
            };
            text(rows).contains(wanted).then_some(())
        });
    }

    fn type_text(&mut self, session: SessionId, line: &str) {
        let bytes = ferrum_proto::Bytes::new(line.as_bytes().to_vec());
        self.link.send(&ClientMessage::Input { session_id: session, bytes }).unwrap();
        self.wait_text(session, line.trim_end());
    }

    /// Closes the sessions and the window and waits for the daemon's end (on Windows the
    /// endpoint has one name for all of a user's daemons).
    fn stop(mut self) {
        for session_id in std::mem::take(&mut self.sessions) {
            self.link.send(&ClientMessage::CloseSession { session_id }).unwrap();
        }
        // Linux drops what was sent when a connection ends with something unread: an answer tells
        // that the daemon took it all. (There is no transfer 0: nothing is staged.)
        let scope = StageScope::Projects;
        self.link.send(&ClientMessage::StageProjects { request: 99, transfer: 0, scope }).unwrap();
        self.wait(|message| {
            matches!(message, DaemonMessage::Transferred { request: 99, .. }).then_some(())
        });
        drop(self.link);
        self.thread.join().unwrap();
    }
}

fn text(rows: &RowBlock) -> String {
    let mut text = String::new();
    for row in rows.rows() {
        for cell in row.unwrap().1 {
            text.push_str(cell.unwrap().text);
        }
        text.push('\n');
    }
    text
}

fn moves(pairs: &[(&str, &str)]) -> Vec<RootMove> {
    let to = |(from, to): &(&str, &str)| RootMove { from: (*from).into(), to: (*to).into() };
    pairs.iter().map(to).collect()
}

fn failed(outcome: &TransferOutcome) -> TransferFailure {
    match outcome {
        TransferOutcome::Failed(failure) => *failure,
        other => panic!("it did not fail: {other:?}"),
    }
}

/// `AC-DATA-01`: "Export on OS A, import on OS B reproduces settings, themes, projects,
/// layouts", with the history that was asked for.
#[test]
fn an_export_reproduces_everything_on_another_computer() {
    let a = Home::new("t-a");
    a.write_config(
        SETTINGS_FILE,
        &(settings_text(17.0)
            + "[appearance.chrome]\nscrollbar_width = 8\n[terminal]\nsearch_refresh_ms = 300\n\
               [shells]\ndefault_profile = \"work\"\n\
               [[shells.profiles]]\nname = \"work\"\ncommand = \"work-shell\"\n"),
    );
    a.write_config(KEYBINDINGS_FILE, BINDINGS);
    a.write_config("themes/mine.toml", THEME);
    let mut daemon = a.start();
    let (front, back) = (a.work("front"), a.work("back"));
    daemon.project("shop", &[front.clone(), back.clone()]);
    let typed = daemon.sessions[0];
    daemon.type_text(typed, "a line of history\r\n");
    let archive = a.export(&ALL);
    let mut expected = a.projects();
    daemon.stop();
    let settings = a.settings();
    fs::remove_dir_all(a.root.join("front")).unwrap();
    fs::remove_dir_all(a.root.join("back")).unwrap();

    let b = Home::new("t-b");
    let spawned = Spawned::default();
    let mut daemon = b.start_with(spawned.clone());
    let preview = b.opened(5, &archive);
    assert_eq!(preview.replace.listed[0].value, "work-shell", "said before it runs");
    assert_eq!(preview.parts, ALL);
    assert_eq!((preview.themes, preview.projects.len()), (1, 1));
    assert_eq!((preview.projects[0].name.as_str(), preview.projects[0].sessions), ("shop", 2));
    assert_eq!(preview.missing_roots, [front.clone(), back.clone()]);
    let roots = moves(&[(&front, &b.work("elsewhere")), (&back, &b.work("other"))]);
    let outcome = b.import(5, ImportMode::Replace, &roots);
    let TransferOutcome::Imported { parts, skipped_shortcuts: 0, .. } = outcome else {
        panic!("{outcome:?}")
    };
    assert_eq!(parts, [Part::Settings, Part::Themes, Part::Projects]);

    assert_eq!(b.settings(), settings);
    assert_eq!(settings.terminal.search_refresh_ms.get(), 300);
    assert_eq!(b.keybindings(), a.keybindings());
    assert_eq!(fs::read_to_string(b.dirs.config.join("themes/mine.toml")).unwrap(), THEME);
    for project in expected.values_mut() {
        remap(project, &roots);
    }
    assert_eq!(b.projects(), expected);
    assert!(expected["shop"].layout.is_some() && expected["shop"].recipe.is_some());
    let session = daemon.session();
    daemon.session();
    daemon.wait_text(session, "a line of history");
    // The running daemon has the settings: the sessions do not start with its own shell.
    assert_eq!(*spawned.0.lock().unwrap(), ["work-shell", "work-shell"]);
    assert!(!staging_dir(&b.dirs.data, 5).exists());
    daemon.stop();
}

#[test]
fn history_is_exported_only_when_asked_for() {
    let home = Home::new("t-h");
    let mut daemon = home.start();
    daemon.project("shop", &[home.work("front")]);
    let typed = daemon.sessions[0];
    daemon.type_text(typed, "a line of history\r\n");
    let archive = home.export(&[Part::Projects]);
    let preview = home.opened(5, &archive);
    assert_eq!(preview.parts, [Part::Projects]);
    assert_eq!(preview.missing_roots, Vec::<String>::new(), "the directory is here");
    assert!(!staging_dir(&home.dirs.data, 5).join(HISTORY_DIR).exists());
    daemon.stop();
}
