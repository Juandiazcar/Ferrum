//! The application: the event loop handler, the process's one [`Glyphs`] (one glyph cache for
//! every window, `docs/03` §2), the daemon state, and the interpretation of the UI's actions.
//!
//! Startup (`FR-SESS-002`, `FR-SESS-003`): the files are read before the event loop runs, the IPC
//! thread connects (starting `ferrumd` if needed); after the daemon's state (`Synced`) the window
//! shows the first project, creating one over the home directory when there is none (Q-30: named
//! after its directory), and its first session, creating one when the project has none; the
//! session is attached at the pane's grid size. The window state is written after the loop ends.

use std::path::{Path, PathBuf};
use std::time::Instant;

use anyhow::Context as _;
use ferrum_config::{Keybindings, Settings, Titlebar, WindowState};
use ferrum_platform::Dirs;
use ferrum_proto::{
    ClientMessage, DaemonMessage, List, ProjectId, Refusal, RefusalReason, SessionEvent, SessionId,
    SessionKind, Text, Viewport,
};
use ferrum_render::font::{Family, Fonts, SystemFonts};
use ferrum_render::{Antialias, Glyphs};
use ferrum_ui::layout::{Platform, TitlebarStyle};
use ferrum_ui::terminal::Update;
use ferrum_ui::{Action, Theme, WindowStyle};
use winit::event_loop::{ControlFlow, EventLoop};

mod commands;
mod handler;
mod scripted;
mod startup;

use crate::Options;
use crate::ipc::{DaemonConnector, Ipc, Link, MeterSetting};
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
}

/// Runs the UI until its window closes.
///
/// # Errors
/// The context of what could not start.
pub(crate) fn run(options: Options) -> anyhow::Result<()> {
    let dirs = Dirs::resolve().context("the per-user directories are unknown")?;
    crate::logging::init(&dirs.state);
    let startup = Startup::load(&dirs, options);
    let event_loop = EventLoop::<UserEvent>::with_user_event().build().context("no event loop")?;
    event_loop.set_control_flow(ControlFlow::Wait);
    let daemon = daemon_path().context("the ferrumd executable is not next to ferrum")?;
    let connector = DaemonConnector { runtime: dirs.runtime.clone(), daemon, started: None };
    let meter = if startup.settings.window.status_bar.memory {
        MeterSetting::On
    } else {
        MeterSetting::Off
    };
    let ipc = Ipc::start(Box::new(connector), meter, event_loop.create_proxy())
        .context("the IPC thread could not start")?;
    let mut app = App::new(startup, ipc)?;
    let result = event_loop.run_app(&mut app).context("the event loop failed");
    startup::save_window_state(&dirs, &app.window_state);
    drop(app); // stops and joins the IPC thread
    result
}

/// `ferrumd` next to this executable.
fn daemon_path() -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?;
    Some(exe.parent()?.join(format!("ferrumd{}", std::env::consts::EXE_SUFFIX)))
}

/// What the UI asked the daemon to create.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Creating {
    Project,
    Session,
}

struct App {
    options: Options,
    settings: Settings,
    keybindings: Keybindings,
    window_state: WindowState,
    glyphs: Glyphs,
    theme: Theme,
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
    /// A project or session creation on its way (one at a time).
    creating: Option<Creating>,
    has_system_fonts: bool,
    actions: Vec<Action>,
    /// When the cursor blinks next (`appearance.cursor_blink_ms`, only while it blinks).
    next_blink: Option<Instant>,
    script: Option<Script>,
    /// Daemon messages that arrived while a script's memory sample was being taken: applied
    /// once it is, so each sample sees the app as it was at its stage (no frame or view change
    /// between the stage and the sample).
    held: Vec<DaemonMessage>,
}

impl App {
    fn new(startup: Startup, ipc: Ipc) -> anyhow::Result<Self> {
        let Startup { options, settings, keybindings, window_state, naming, script } = startup;
        let fonts = Fonts::new(Family::Embedded, None).context("the embedded font is unusable")?;
        let cache = usize::from(settings.performance.glyph_cache_mib.get()).saturating_mul(MIB);
        let mut glyphs = Glyphs::new(fonts, cache);
        // `docs/02` §6: LCD text only over opaque backgrounds; the window is opaque, and the
        // renderer falls back to grayscale over a translucent backdrop by itself.
        glyphs.set_antialias(if settings.appearance.lcd_text {
            Antialias::Lcd
        } else {
            Antialias::Grayscale
        });
        let theme = theme(&settings)?;
        if settings.appearance.font_family != ferrum_config::DEFAULT_FONT_FAMILY {
            ipc.scan_fonts();
        }
        Ok(Self {
            options,
            settings,
            keybindings,
            window_state,
            glyphs,
            theme,
            window: None,
            ipc,
            link: None,
            protocol_minor: None,
            state: ClientState::new(naming),
            daemon_pid: None,
            shown: None,
            focused: None,
            extras: Extras::default(),
            creating: None,
            has_system_fonts: false,
            actions: Vec::new(),
            next_blink: None,
            script,
            held: Vec::new(),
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
        let model = self.state.model((self.shown, self.focused), self.extras.clone());
        if let Some(window) = &mut self.window
            && window.view.set_model(model)
        {
            window.window.request_redraw();
        }
    }

    fn daemon_message(&mut self, message: &DaemonMessage) {
        self.state.apply(message);
        if let Some(version) = refused_version(message) {
            self.extras.refused = Some(version);
        }
        if let DaemonMessage::Welcome { protocol_version } = message {
            self.protocol_minor = Some(protocol_version.minor);
            if let Some(window) = &mut self.window {
                window.view.set_protocol_minor(protocol_version.minor);
            }
        }
        self.apply_to_view(message);
        if self.state.is_synced {
            self.ensure_session();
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
        match window.view.apply(message) {
            Ok(Update::Redraw) => {
                // The daemon already paces frames (`docs/02` §4: damage coalesced per frame
                // interval): paint now rather than wait for the platform's next redraw cycle.
                self.script_echo();
                self.paint();
            }
            Ok(Update::Reattach) => {
                let viewport = window.view.terminal().grid_size();
                if let Some(session) = self.focused {
                    self.attach(session, viewport);
                }
            }
            Ok(Update::Rescroll(offset)) => {
                if let Some(session_id) = self.focused {
                    self.send(&ClientMessage::Scroll { session_id, offset });
                }
            }
            Ok(Update::None) => {}
            Err(error) => tracing::warn!(%error, "a row from the daemon did not decode"),
        }
    }

    /// Shows the first project and its first session, creating them when missing.
    fn ensure_session(&mut self) {
        if self.focused.is_some_and(|session| self.state.has_session(session)) {
            return;
        }
        let Some(project) = self.state.first_project() else {
            if self.creating.is_none() {
                self.creating = Some(Creating::Project);
                self.create_project();
            }
            return;
        };
        self.shown = Some(project);
        let Some(&session) = self.state.sessions_of(project).first() else {
            if self.creating != Some(Creating::Session) {
                self.creating = Some(Creating::Session);
                let kind = SessionKind::Terminal;
                self.send(&ClientMessage::CreateSession { project_id: project, kind, root: 0 });
            }
            return;
        };
        self.creating = None;
        self.focus(session);
    }

    fn create_project(&mut self) {
        let home =
            std::env::home_dir().or_else(|| std::env::current_dir().ok()).unwrap_or_default();
        let name =
            home.file_name().map_or_else(|| home.to_string_lossy(), |name| name.to_string_lossy());
        let Ok(roots) = List::new(vec![Text::new(home.to_string_lossy())]) else { return };
        self.send(&ClientMessage::CreateProject { name: Text::new(name), roots });
    }

    fn focus(&mut self, session: SessionId) {
        if self.focused == Some(session) {
            return;
        }
        if let Some(previous) = self.focused {
            self.send(&ClientMessage::Detach { session_id: previous });
        }
        self.focused = Some(session);
        self.state.mark_seen(session);
        let viewport = self.window.as_mut().and_then(|window| {
            window.view.clear_terminal();
            window.view.terminal().grid_size()
        });
        self.attach(session, viewport);
        self.request_branch();
    }

    fn attach(&mut self, session_id: SessionId, viewport: Option<Viewport>) {
        let Some(viewport) = viewport else { return };
        self.send(&ClientMessage::Attach { session_id, viewport, want_scrollback_rows: 0 });
    }

    /// Asks the IPC thread for the focused session's branch.
    fn request_branch(&self) {
        let dir = self.focused.and_then(|session| self.state.branch_dir(session));
        if let Some(dir) = dir.filter(|dir| Path::new(dir).is_absolute()) {
            self.ipc.read_branch(PathBuf::from(dir));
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

/// The theme of the settings: Ferrum Dark, the only built-in theme until WP-13 adds the others.
fn theme(settings: &Settings) -> anyhow::Result<Theme> {
    let theme = Theme::ferrum_dark().context("the built-in theme is invalid")?;
    if settings.appearance.theme != theme.name {
        tracing::warn!("the configured theme is not available yet; Ferrum Dark is used");
    }
    Ok(theme)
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
