//! The application: the event loop handler, the process's one [`Glyphs`] (one glyph cache for
//! every window, `docs/03` §2), the daemon state, and the interpretation of the UI's actions.
//!
//! Startup (`FR-SESS-002`, `FR-SESS-003`): the files are read before the event loop runs, the IPC
//! thread connects (starting `ferrumd` if needed); after the daemon's state (`Synced`) the window
//! shows the first project and its first session, opening the project when it has none (its
//! startup recipe, `FR-PROJ-007`); with no project it shows the empty state (`docs/09` §2). The
//! session is attached at the pane's grid size. The window state is written after the loop ends.

use std::path::PathBuf;
use std::time::Instant;

use anyhow::Context as _;
use ferrum_config::{Keybindings, Settings, Theme as ThemeFile, Titlebar, WindowState};
use ferrum_platform::Dirs;
use ferrum_proto::{
    ClientMessage, DaemonMessage, ProjectId, Refusal, RefusalReason, SessionEvent, SessionId,
    Viewport,
};
use ferrum_render::Glyphs;
use ferrum_render::font::{Family, Fonts, SystemFonts};
use ferrum_ui::layout::{Platform, TitlebarStyle};
use ferrum_ui::{Action, Theme, WindowStyle};
use winit::event_loop::{ControlFlow, EventLoop};

mod bell;
mod clipboard;
mod closing;
mod commands;
mod handler;
mod panes;
mod projects;
mod recent;
mod scripted;
mod search;
mod settings;
mod startup;
mod transfer;

use crate::Options;
use crate::ipc::{DaemonConnector, HelperPicker, Ipc, Link};
use crate::script::Script;
use crate::state::{ClientState, Extras};
use crate::window::AppWindow;
use startup::Startup;

/// Bytes in a MiB (the glyph cache setting is in MiB).
const MIB: usize = 1 << 20;
/// Font size steps of *Font bigger/smaller* in points (= logical px, Q-36).
const FONT_STEP: f32 = 1.0;

/// Events from the IPC thread.
#[derive(Debug)]
pub(crate) enum UserEvent {
    /// Connected and greeted: the daemon's process id and the connection to send to.
    Connected {
        /// The daemon's process id.
        daemon_pid: u32,
        /// Frames to the daemon are sent with it ([`Ipc::send`]).
        link: Link,
    },
    /// A message from the daemon.
    Daemon(Box<DaemonMessage>),
    /// The connection ended.
    Disconnected,
    /// Ferrum's memory (UI plus daemon) in bytes.
    Memory(u64),
    /// The branch of a directory.
    Branch {
        /// The directory asked for.
        dir: PathBuf,
        /// Its branch, if it is in a repository.
        branch: Option<String>,
    },
    /// The system fonts, scanned.
    Fonts(Box<SystemFonts>),
    /// A test script's memory sample was taken.
    Sampled(crate::script::Stage),
    /// What paths name (`Action::InspectPaths`).
    Inspected(Vec<(PathBuf, ferrum_ui::edit::DirInfo)>),
    /// The branches of directories (the sidebar's session chips).
    Branches(Vec<(PathBuf, Option<String>)>),
    /// A helper process answered: a picker (ADR 0025), an export or an import.
    Picked {
        /// The token of the request.
        token: u64,
        /// The answer.
        picked: crate::pick::Picked,
    },
    /// A clipboard was read (`ipc::DeskChore::Read`).
    Pasted {
        /// The token of the read.
        token: u64,
        /// What it gave.
        pasted: crate::ipc::Pasted,
    },
    /// The clipboard could not be written.
    ClipboardFailed,
    /// The program that opens a link did not start.
    LaunchFailed,
    /// A chore of the settings was done (`ipc::SettingsChore`).
    Settings(crate::ipc::SettingsAnswer),
}

/// Runs the UI until its window closes.
///
/// # Errors
/// The context of what could not start.
pub(crate) fn run(options: Options) -> anyhow::Result<()> {
    let dirs = Dirs::resolve().context("the per-user directories are unknown")?;
    crate::logging::init(&dirs.state);
    // Kept until the end: another window must not take this one's staged files for leftovers.
    let _present: Option<crate::transfer::Presence> = crate::transfer::recover(&dirs);
    let startup = Startup::load(&dirs, options);
    let event_loop = EventLoop::<UserEvent>::with_user_event().build().context("no event loop")?;
    event_loop.set_control_flow(ControlFlow::Wait);
    let daemon = daemon_path().context("the ferrumd executable is not next to ferrum")?;
    let connector = DaemonConnector { runtime: dirs.runtime.clone(), daemon, started: None };
    let meter = settings::meter(&startup.settings);
    let exe = std::env::current_exe().context("the ferrum executable is unknown")?;
    let picker = HelperPicker::new(exe);
    let clipboard = Box::new(ferrum_platform::clipboard::SystemClipboard::default());
    let services: crate::ipc::Services = (Box::new(connector), Box::new(picker), clipboard);
    let ipc = Ipc::start(services, meter, event_loop.create_proxy())
        .context("the IPC thread could not start")?;
    let mut app = App::new(startup, ipc)?;
    let result = event_loop.run_app(&mut app).context("the event loop failed");
    startup::save_window_state(&dirs, &app.state_to_keep());
    drop(app); // stops and joins the IPC thread
    result
}

/// `ferrumd` next to this executable.
fn daemon_path() -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?;
    Some(exe.parent()?.join(format!("ferrumd{}", std::env::consts::EXE_SUFFIX)))
}

struct App {
    options: Options,
    settings: Settings,
    keybindings: Keybindings,
    window_state: WindowState,
    /// The projects shown last (`recent.rs`).
    recent: recent::Recent,
    glyphs: Glyphs,
    theme: Theme,
    /// What `theme` was made of.
    theme_file: ThemeFile,
    window: Option<AppWindow>,
    ipc: Ipc,
    link: Option<Link>,
    /// The protocol minor negotiated with the daemon (`Welcome`), for the window.
    protocol_minor: Option<u16>,
    state: ClientState,
    daemon_pid: Option<u32>,
    shown: Option<ProjectId>,
    focused: Option<SessionId>,
    extras: Extras,
    /// The last id given out (`App::next_id`).
    last_id: u64,
    /// What the window waits for from the daemon (`projects.rs`).
    pending: projects::Pending,
    /// The export or import under way (`transfer.rs`).
    transfer: transfer::Transfer,
    /// Whether stored layouts show in this launch (`panes.rs`).
    restore: panes::Restore,
    has_system_fonts: bool,
    actions: Vec<Action>,
    /// When the cursor blinks next (`appearance.cursor_blink_ms`, only while it blinks).
    next_blink: Option<Instant>,
    script: Option<Script>,
    /// Daemon messages that arrived while a script's memory sample was being taken: applied
    /// once it is, so each sample sees the app as it was at its stage (no frame or view change
    /// between the stage and the sample).
    held: Vec<DaemonMessage>,
    /// Copies and clipboard reads waiting for answers (WP-11).
    clip: clipboard::Clip,
    /// The window closes once its sessions have (`closing.rs`).
    is_leaving: bool,
    /// Where the settings' files are, and what a change waits for (`settings.rs`).
    places: settings::Places,
    settling: settings::Settling,
    /// Where pasted images are saved (`terminal.clips_dir`, else `runtime_dir/clips`).
    clips_dir: PathBuf,
    /// The login shell's program, the shell of sessions without a profile.
    default_shell: String,
    /// This machine's host name, for `file:` links (`docs/10` §3 item 6).
    host: String,
}

impl App {
    fn new(startup: Startup, ipc: Ipc) -> anyhow::Result<Self> {
        let Startup {
            options,
            settings,
            keybindings,
            window_state,
            naming,
            script,
            desk,
            theme: theme_file,
        } = startup;
        let fonts = Fonts::new(Family::Embedded, None).context("the embedded font is unusable")?;
        let mut glyphs = Glyphs::new(fonts, settings::glyph_cache(&settings));
        glyphs.set_antialias(settings::antialias(&settings));
        glyphs.set_ligatures(&settings.appearance.ligature_fonts);
        let theme_file = theme_file.context("the built-in theme is invalid")?;
        let theme = settings::theme(&theme_file, &settings);
        let clips_dir = desk.places.clips_dir(&settings);
        let restore = panes::Restore::of(settings.projects.restore_last_layout);
        if theme.fonts.family(&settings.appearance) != ferrum_config::DEFAULT_FONT_FAMILY {
            ipc.scan_fonts();
        }
        Ok(Self {
            options,
            settings,
            keybindings,
            recent: recent::Recent::of(&window_state),
            window_state,
            glyphs,
            theme,
            theme_file,
            window: None,
            ipc,
            link: None,
            protocol_minor: None,
            state: ClientState::new(naming),
            daemon_pid: None,
            shown: None,
            focused: None,
            extras: Extras::default(),
            last_id: 0,
            pending: projects::Pending::default(),
            transfer: transfer::Transfer::default(),
            restore,
            has_system_fonts: false,
            actions: Vec::new(),
            next_blink: None,
            script,
            held: Vec::new(),
            clip: clipboard::Clip::default(),
            clips_dir,
            is_leaving: false,
            places: desk.places,
            settling: settings::Settling::default(),
            default_shell: desk.default_shell,
            host: desk.host,
        })
    }

    fn style(&self) -> WindowStyle {
        let native =
            self.options.native_titlebar || self.settings.window.titlebar == Titlebar::Native;
        let titlebar = if native { TitlebarStyle::Native } else { TitlebarStyle::Custom };
        WindowStyle { platform: Platform::current(), titlebar }
    }

    /// Sends `message` to the daemon: encoded here, written by the IPC thread (`docs/05` §5);
    /// a failed write ends the connection, which the IPC thread then reports.
    fn send(&mut self, message: &ClientMessage) {
        let Some(link) = self.link else { return };
        let mut frame = Vec::new();
        if let Err(error) = ferrum_proto::encode_frame(message, &mut frame) {
            return tracing::warn!(%error, "a message could not be encoded");
        }
        self.ipc.send(link, &frame);
    }

    /// Hands the model to the window and asks for a frame when it changed.
    fn refresh_model(&mut self) {
        self.note_shown();
        let mut model = self.state.model((self.shown, self.focused), self.extras.clone());
        model.layout = self.shown_layout();
        if let Some(window) = &mut self.window
            && window.view.set_model(model)
        {
            window.window.request_redraw();
        }
    }

    fn daemon_message(&mut self, message: &DaemonMessage) {
        if self.is_muted(message) {
            return;
        }
        self.state.apply(message);
        self.keep_leaving(message);
        self.bell(message);
        self.project_message(message);
        self.pane_message(message);
        if let Some(version) = refused_version(message) {
            self.extras.refused = Some(version);
        }
        if let DaemonMessage::Welcome { protocol_version } = message {
            self.protocol_minor = Some(protocol_version.minor);
            if let Some(window) = &mut self.window {
                window.view.set_protocol_minor(protocol_version.minor);
            }
            self.settle_daemon();
            self.find_installed(); // no helper runs without a connection
        }
        self.apply_to_view(message);
        self.clipboard_message(message);
        if self.state.is_synced && !self.is_leaving {
            self.ensure_session();
            if crate::state::changes_dirs(message) {
                self.read_branches();
            }
        }
        if let DaemonMessage::SessionEvent { session_id, event: SessionEvent::CwdChanged(_) } =
            message
            && Some(*session_id) == self.focused
        {
            self.request_branch();
        }
        self.refresh_model();
    }

    fn apply_to_view(&mut self, message: &DaemonMessage) {
        let Some(window) = &mut self.window else { return };
        match window.view.apply(message, &mut self.actions) {
            Ok(true) => {
                // The daemon already paces frames (`docs/02` §4: damage coalesced per frame
                // interval): paint now rather than wait for the platform's next redraw cycle.
                self.script_echo();
                self.paint();
            }
            Ok(false) => {}
            Err(error) => tracing::warn!(%error, "a row from the daemon did not decode"),
        }
    }

    /// Focuses `session`: the window shows its project (`FR-UI-018`) and its pane, which takes
    /// the place of the focused one when the layout does not show it yet (`panes.rs`); the
    /// window attaches it at the pane's grid size (`Action::AttachSession`).
    pub(super) fn focus(&mut self, session: SessionId) {
        if self.focused == Some(session) {
            return;
        }
        let previous = self.focused.replace(session);
        self.shown = self.state.project_of(session).or(self.shown);
        self.show_in_pane(session, previous);
        self.state.mark_seen(session);
        self.refresh_cwd();
        self.request_branch();
    }

    /// Attaches a pane to `session_id` at its grid size.
    fn attach(&mut self, session_id: SessionId, viewport: Viewport) {
        self.send(&ClientMessage::Attach { session_id, viewport, want_scrollback_rows: 0 });
    }

    /// Asks the IPC thread for the focused session's branch.
    fn request_branch(&self) {
        let dir = self.focused.and_then(|session| self.state.branch_dir(session));
        if let Some(dir) = dir.filter(|dir| dir.is_absolute()) {
            self.ipc.read_branch(dir.to_path_buf());
        }
    }
}

/// The daemon's version when it refused this UI's protocol version, for the status bar's
/// restart offer (`docs/02` §4); `None` for any other message, a refused nonce included.
fn refused_version(message: &DaemonMessage) -> Option<String> {
    let DaemonMessage::Refused(Refusal { daemon_version, reason: RefusalReason::VersionMismatch }) =
        message
    else {
        return None;
    };
    Some(format!("{}.{}", daemon_version.major, daemon_version.minor))
}

#[cfg(test)]
mod tests {
    use ferrum_proto::{PROTOCOL_VERSION, ProtocolVersion};

    use super::*;

    fn refusal(reason: RefusalReason) -> DaemonMessage {
        let daemon_version = ProtocolVersion { major: 9, minor: 4 };
        DaemonMessage::Refused(Refusal { daemon_version, reason })
    }

    #[test]
    fn only_a_version_mismatch_offers_the_restart() {
        let mismatch = refused_version(&refusal(RefusalReason::VersionMismatch));
        assert_eq!(mismatch.as_deref(), Some("9.4"));
        assert_eq!(refused_version(&refusal(RefusalReason::BadNonce)), None, "a stale nonce");
        let welcome = DaemonMessage::Welcome { protocol_version: PROTOCOL_VERSION };
        assert_eq!(refused_version(&welcome), None);
    }
}
