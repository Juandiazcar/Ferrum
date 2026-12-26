//! The application: the event loop handler, the process's one [`Glyphs`] (one glyph cache for
//! every window, `docs/03` §2), the daemon state, and the interpretation of the UI's actions.
//!
//! Startup (`FR-SESS-002`, `FR-SESS-003`): the files are read before the event loop runs, the IPC
//! thread connects (starting `ferrumd` if needed); after the daemon's state (`Synced`) the window
//! shows the first project and its first session, opening the project when it has none (its
//! startup recipe, `FR-PROJ-007`); with no project it shows the empty state (`docs/09` §2). The
//! session is attached at the pane's grid size. The window state is written as the loop ends.

use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use anyhow::Context as _;
use ferrum_app::update::{Installation, Package, own_program};
use ferrum_config::{Keybindings, Settings, Theme as ThemeFile, WindowState};
use ferrum_platform::Dirs;
use ferrum_platform::memory::ReleaseTimer;
use ferrum_proto::{ClientMessage, DaemonMessage, ProjectId, SessionId, Viewport};
use ferrum_render::Glyphs;
use ferrum_render::font::{Family, Fonts, SystemFonts};
use ferrum_ui::model::Model;
use ferrum_ui::{Action, Theme};
use winit::event_loop::{ControlFlow, EventLoop};

mod bell;
mod clipboard;
mod closing;
mod commands;
mod desktop;
mod handler;
mod images;
mod incoming;
#[cfg(target_os = "macos")]
mod menus;
mod panes;
mod projects;
mod recent;
mod scripted;
mod search;
mod set_aside;
mod settings;
mod startup;
mod transfer;
mod updates;
mod windows;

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
/// How long a change waits for another frame to show it: a new memory figure, and a view that
/// scrolled, whose rows the daemon sends unless the session has no terminal at the moment.
const FRAME_WAIT: Duration = Duration::from_millis(100);

/// Events from the IPC thread, and from the menu bar of macOS.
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
    /// The window manager said whether it calls for native titlebars.
    Frames(desktop::Frames),
    /// An item of the menu bar was chosen.
    #[cfg(target_os = "macos")]
    Menu(crate::menu::Item),
}

/// Runs the UI until its last window closes.
///
/// # Errors
/// The context of what could not start.
pub(crate) fn run(mut options: Options) -> anyhow::Result<()> {
    let dirs = Dirs::resolve().context("the per-user directories are unknown")?;
    crate::logging::init(&dirs.state);
    // Kept until the end: another start leaves this one's programs in place (`FR-DIST-002`).
    let _running = crate::declare_running(&dirs.state, &mut options);
    // Kept until the end: another window must not take this one's staged files for leftovers.
    let _present: Option<crate::transfer::Presence> = crate::transfer::recover(&dirs);
    let startup = Startup::load(&dirs, options);
    let mut builder = EventLoop::<UserEvent>::with_user_event();
    #[cfg(target_os = "macos")]
    winit::platform::macos::EventLoopBuilderExtMacOS::with_default_menu(&mut builder, false);
    let event_loop = builder.build().context("no event loop")?;
    #[cfg(target_os = "macos")]
    crate::menu::listen(event_loop.create_proxy());
    event_loop.set_control_flow(ControlFlow::Wait);
    let daemon = daemon_program().context("the ferrumd executable is not next to ferrum")?;
    let connector = DaemonConnector { runtime: dirs.runtime.clone(), daemon, started: None };
    let meter = settings::meter(&startup.settings);
    let exe = own_program().context("the ferrum executable is unknown")?;
    let picker = HelperPicker::new(exe);
    let clipboard = Box::new(ferrum_platform::clipboard::SystemClipboard::default());
    let services: crate::ipc::Services = (Box::new(connector), Box::new(picker), clipboard);
    let ipc = Ipc::start(services, meter, event_loop.create_proxy())
        .context("the IPC thread could not start")?;
    let mut app = App::new(startup, ipc)?;
    app.desktop.events = Some(Arc::new(event_loop.create_proxy()));
    let result = event_loop.run_app(&mut app).context("the event loop failed");
    if result.is_err() {
        app.wrap_up(); // it ended without telling so
    }
    drop(app); // stops and joins the IPC thread
    result
}

/// `ferrumd` next to this executable and its arguments. Inside an `AppImage` it is the image
/// itself, told to run `ferrumd` (`packaging/linux/AppRun`): what this one mounted goes away with
/// it, and the daemon stays.
fn daemon_program() -> Option<(PathBuf, &'static [&'static str])> {
    if let Some(here) = Installation::find()
        && here.package == Package::AppImage
    {
        return Some((here.root, &["--ferrumd"]));
    }
    let exe = own_program()?;
    Some((exe.parent()?.join(format!("ferrumd{}", std::env::consts::EXE_SUFFIX)), &[]))
}

/// The glyphs of the embedded font, drawn as `settings` say.
fn glyphs(settings: &Settings) -> anyhow::Result<Glyphs> {
    let fonts = Fonts::new(Family::Embedded, None).context("the embedded font is unusable")?;
    let mut glyphs = Glyphs::new(fonts, settings::glyph_cache(settings));
    glyphs.set_antialias(settings::antialias(settings));
    glyphs.set_ligatures(&settings.appearance.ligature_fonts);
    Ok(glyphs)
}

/// Asks for the system's fonts when the font of `theme` and `settings` is one of them.
fn scan_family(ipc: &Ipc, theme: &Theme, settings: &Settings) {
    if theme.fonts.family(&settings.appearance) != ferrum_config::DEFAULT_FONT_FAMILY {
        ipc.scan_fonts();
    }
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
    /// The window in hand (`windows.rs`), as are the fields about one window below.
    window: Option<AppWindow>,
    /// The other windows.
    others: Vec<windows::Parked>,
    /// The window's number, in the order they were asked for (a test script names it).
    number: u32,
    last_number: u32,
    /// The window goes once what is under way is done (`settle_windows`).
    is_closed: bool,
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
    /// How often the user chose what to show, in any window.
    choices: u64,
    /// What the window waits for from the daemon (`projects.rs`).
    pending: projects::Pending,
    /// The checks for updates (`updates.rs`).
    updates: updates::Updates,
    /// The export or import under way (`transfer.rs`).
    transfer: transfer::Transfer,
    /// Whether stored layouts show in this launch (`panes.rs`).
    restore: panes::Restore,
    has_system_fonts: bool,
    /// When freed memory is given back.
    release: ReleaseTimer,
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
    /// What the windows ask of the images (`images.rs`).
    image_requests: images::Requests,
    ending: closing::Ending,
    desktop: desktop::Desktop,
    /// Where the settings' files are, and what a change waits for (`settings.rs`).
    places: settings::Places,
    settling: settings::Settling,
    /// Where pasted images are saved (`terminal.clips_dir`, else `runtime_dir/clips`).
    clips_dir: PathBuf,
    /// The login shell's program, the shell of sessions without a profile.
    default_shell: String,
    /// This machine's host name, for `file:` links (`docs/10` §3 item 6).
    host: String,
    /// Files that could not be used (`set_aside.rs`).
    set_aside: set_aside::SetAside,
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
            set_aside,
        } = startup;
        let theme_file = theme_file.context("the built-in theme is invalid")?;
        let theme = settings::theme(&theme_file, &settings);
        let clips_dir = desk.places.clips_dir(&settings);
        scan_family(&ipc, &theme, &settings);
        Ok(Self {
            glyphs: glyphs(&settings)?, // before `settings` moves, as `restore`
            restore: panes::Restore::of(settings.projects.restore_last_layout),
            options,
            settings,
            keybindings,
            recent: recent::Recent::of(&window_state),
            ending: closing::Ending::of(&window_state),
            window_state,
            theme,
            theme_file,
            window: None,
            others: Vec::new(),
            number: 1,
            last_number: 1,
            is_closed: false,
            ipc,
            link: None,
            protocol_minor: None,
            state: ClientState::new(naming),
            daemon_pid: None,
            shown: None,
            focused: None,
            extras: Extras::default(),
            last_id: 0,
            choices: 0,
            pending: projects::Pending::default(),
            updates: updates::Updates::new(desk.next_check, options.update),
            transfer: transfer::Transfer::default(),
            has_system_fonts: false,
            release: ReleaseTimer::default(),
            actions: Vec::new(),
            next_blink: None,
            script,
            held: Vec::new(),
            clip: clipboard::Clip::default(),
            image_requests: images::Requests::default(),
            clips_dir,
            desktop: desktop::Desktop::default(),
            places: desk.places,
            settling: settings::Settling::default(),
            default_shell: desk.default_shell,
            host: desk.host,
            set_aside: set_aside::SetAside::new(set_aside),
        })
    }

    /// Sends `message` to the daemon: encoded here, written by the IPC thread (`docs/05` §5);
    /// a failed write ends the connection, which the IPC thread then reports.
    fn send(&mut self, message: &ClientMessage) {
        let Some(link) = self.link else { return };
        if self.state.is_frozen && names_session(message) {
            return; // another daemon may give that number to another session
        }
        let mut frame = Vec::new();
        if let Err(error) = ferrum_proto::encode_frame(message, &mut frame) {
            return tracing::warn!(%error, "a message could not be encoded");
        }
        self.ipc.send(link, &frame);
    }

    /// The model of the daemon's state.
    fn synced_model(&mut self) -> Model {
        self.note_shown();
        let model = self.state.model((self.shown, self.focused), self.extras.clone());
        let (set_aside, unspilled) = (self.set_aside.news(), self.set_aside.unspilled());
        Model { layout: self.shown_layout(), set_aside, unspilled, ..model }
    }

    /// The model while the daemon is not reached, or told only a part of its state: what the
    /// window showed last (`docs/09` §12: "sessions shown frozen").
    fn frozen_model(&self) -> Model {
        let shown = self.window.as_ref().map(|window| window.view.model().clone());
        let refused = self.extras.refused.clone();
        let (set_aside, unspilled) = (self.set_aside.news(), self.set_aside.unspilled());
        Model { is_connected: false, refused, set_aside, unspilled, ..shown.unwrap_or_default() }
    }

    /// Hands the model to the window and asks for a frame when it changed.
    fn refresh_model(&mut self) {
        if self.update_model()
            && let Some(window) = &self.window
        {
            window.window.request_redraw();
        }
    }

    /// Shows the memory figure with the next frame, or soon in one of its own: between the frames
    /// of a scroll or of output, one more leaves them without a free buffer, and the user waits
    /// a display interval for what the figure does not hurry.
    fn refresh_meter(&mut self) {
        if self.update_model() {
            self.paint_soon();
        }
    }

    /// Asks for a frame in [`FRAME_WAIT`], unless another one is painted before.
    fn paint_soon(&mut self) {
        let Some(window) = &mut self.window else { return };
        match window.visibility {
            crate::ipc::Visibility::Visible => window.retry.later(Instant::now() + FRAME_WAIT),
            crate::ipc::Visibility::Hidden => window.window.request_redraw(), // the system holds it back
        }
    }

    /// Gives the window its new model; `true` when that changed something.
    fn update_model(&mut self) -> bool {
        let model = if self.state.is_synced { self.synced_model() } else { self.frozen_model() };
        let Some(window) = &mut self.window else { return false };
        window.name_after(model.shown_project().map(|project| project.name.as_str()));
        window.view.set_model(model)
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

/// Whether `message` has the number of a session: the one it is about, or those of a layout.
fn names_session(message: &ClientMessage) -> bool {
    message.session_id().is_some() || matches!(message, ClientMessage::SaveLayout { .. })
}
