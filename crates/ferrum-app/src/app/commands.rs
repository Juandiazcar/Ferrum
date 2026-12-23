//! Interpreting the UI's actions: the session-level ones (input, scroll, resize, focus) go to
//! the daemon; commands (`docs/09` §7) act on the daemon or the window; the system fonts arrive
//! from the IPC thread.

use ferrum_config::{FontSize, WindowState};
use ferrum_proto::{ClientMessage, SessionKind};
use ferrum_render::font::{Family, Fonts, SystemFonts};
use ferrum_ui::{Action, Command};
use winit::event_loop::ActiveEventLoop;

use super::{App, FONT_STEP};

impl App {
    pub(super) fn run_actions(&mut self, event_loop: &ActiveEventLoop) {
        // An action can produce others (a drop is pasted as input): they run now too, not with
        // the next event.
        while !self.actions.is_empty() {
            for action in std::mem::take(&mut self.actions) {
                let Some(window) = &mut self.window else { break };
                let Some(action) = window.act(action) else { continue };
                if let Some(Action::CloseWindow) = self.dispatch(action) {
                    event_loop.exit();
                }
            }
        }
        if self.has_left() {
            event_loop.exit();
        }
        self.settle_window(event_loop);
        self.refresh_model();
    }

    /// Runs one action of the window that is not the window's own (`AppWindow::act`); returns
    /// the one that needs the event loop (`CloseWindow`).
    pub(super) fn dispatch(&mut self, action: Action) -> Option<Action> {
        let action = self.project_action(action)?;
        let action = self.clipboard_action(action)?;
        let action = self.search_action(action)?;
        match self.pane_action(action)? {
            Action::Input { session, bytes } => {
                self.state.mark_seen(session); // whoever types there saw what it had to tell
                self.send(&ClientMessage::Input {
                    session_id: session,
                    bytes: ferrum_proto::Bytes::new(bytes),
                });
            }
            Action::Scroll { session, offset } => {
                self.send(&ClientMessage::Scroll { session_id: session, offset });
            }
            Action::ResizeSession { session, viewport } => {
                self.send(&ClientMessage::Resize { session_id: session, viewport });
            }
            Action::FocusSession(session) => self.focus(session),
            Action::AttachSession { session, viewport } => self.attach(session, viewport),
            Action::Images(message) => self.send(&message),
            Action::DetachSession(session_id) => self.send(&ClientMessage::Detach { session_id }),
            Action::Animate(delay) => self.animate_after(delay),
            Action::Command(command) => self.command(command),
            Action::Settings(request) => self.settings_request(request),
            Action::SidebarResized(width) => {
                let state = &self.window_state;
                let size = (f64::from(state.width.get()), f64::from(state.height.get()));
                self.window_state = WindowState::new(size, state.position, Some(width));
            }
            Action::CloseWindow if self.close() => return Some(Action::CloseWindow),
            Action::Leave(leaving) if self.leave(leaving) => return Some(Action::CloseWindow),
            _ => {}
        }
        None
    }

    /// Arms the window's animation step (the refused-split shake): one wake-up after `delay`,
    /// replaced by a newer one; the event loop calls `WindowView::animate` then, which asks for
    /// the next step or none (`handler.rs`, `NFR-PERF-06`: no wake-up once it ends).
    fn animate_after(&mut self, delay: std::time::Duration) {
        self.pending.animation_at = Some(std::time::Instant::now() + delay);
    }
}

/// The animation wake-up (`pending.animation_at`) at `now`: when it is due it is consumed and the
/// window, if there is one, takes its next step, pushing its actions (the next `Animate`, if
/// any) into `actions`; `true` when it fired. A wake-up never stays due, so the loop never spins.
pub(super) fn step_animation(
    pending: &mut super::projects::Pending,
    view: Option<&mut ferrum_ui::WindowView>,
    now: std::time::Instant,
    actions: &mut Vec<Action>,
) -> bool {
    if pending.animation_at.is_none_or(|at| at > now) {
        return false;
    }
    pending.animation_at = None;
    if let Some(view) = view {
        view.animate(actions);
    }
    true
}

impl App {
    fn command(&mut self, command: Command) {
        match command {
            Command::NewSession => {
                if let Some(project_id) = self.shown {
                    let root = self.new_session_root(project_id);
                    self.send(&ClientMessage::CreateSession {
                        project_id,
                        kind: SessionKind::Terminal,
                        root,
                    });
                }
            }
            Command::CloseSession => {
                if let Some(session_id) = self.focused.take() {
                    self.send(&ClientMessage::CloseSession { session_id });
                }
            }
            Command::NextSession | Command::PreviousSession | Command::GoToSession(_) => {
                self.cycle(command);
            }
            Command::NextProject => self.cycle_project(super::projects::Direction::Forward),
            Command::PreviousProject => self.cycle_project(super::projects::Direction::Backward),
            Command::FontBigger | Command::FontSmaller | Command::FontReset => self.font(command),
            Command::ToggleFullscreen => {
                if let Some(window) = &self.window {
                    window.toggle_fullscreen();
                }
            }
            Command::RestartDaemon => self.restart_daemon(),
            Command::Settings => self.open_settings(),
            Command::CommandPalette => {
                if let Some(window) = &mut self.window {
                    window.view.open_palette();
                    window.window.request_redraw();
                }
            }
            other => tracing::debug!(?other, "this command arrives with a later work package"),
        }
    }

    /// Stops a daemon that refused this UI's protocol version and lets the IPC thread start a
    /// new one (`docs/02` §4).
    fn restart_daemon(&mut self) {
        if self.extras.refused.is_none() {
            return;
        }
        if let Some(pid) = self.daemon_pid
            && let Err(error) = ferrum_platform::autostart::terminate_daemon(pid)
        {
            tracing::warn!(kind = ?error.kind(), "the old daemon could not be stopped");
        }
        self.extras.refused = None;
        self.ipc.reconnect();
    }

    fn cycle(&mut self, command: Command) {
        let Some(project) = self.shown else { return };
        let sessions = self.state.sessions_of(project);
        let current =
            self.focused.and_then(|id| sessions.iter().position(|s| *s == id)).unwrap_or(0);
        let count = sessions.len();
        let target = match command {
            Command::NextSession => (current + 1) % count.max(1),
            Command::PreviousSession => (current + count.max(1) - 1) % count.max(1),
            Command::GoToSession(number) => usize::from(number).saturating_sub(1),
            _ => current,
        };
        if let Some(&session) = sessions.get(target) {
            self.focus(session);
        }
    }

    fn font(&mut self, command: Command) {
        let Some(window) = &mut self.window else { return };
        let configured = self.theme.fonts.size(&self.settings.appearance).get();
        let size = match command {
            Command::FontBigger => window.view.font_size() + FONT_STEP,
            Command::FontSmaller => window.view.font_size() - FONT_STEP,
            _ => configured,
        };
        window.view.set_font_size(size.clamp(FontSize::MIN, FontSize::MAX));
        window.window.request_redraw();
    }

    /// The system fonts arrived (lazily, `docs/07` §5): the configured family or the fallbacks
    /// for characters the embedded font lacks.
    pub(super) fn system_fonts(&mut self, system: SystemFonts) {
        self.has_system_fonts = true;
        let family = self.theme.fonts.family(&self.settings.appearance);
        let family = if family == ferrum_config::DEFAULT_FONT_FAMILY {
            Family::Embedded
        } else {
            Family::System(family)
        };
        let fonts = Fonts::new(family, Some(system)).or_else(|error| {
            tracing::warn!(%error, "the configured font family is not usable; the embedded font is used");
            Fonts::new(Family::Embedded, None)
        });
        if let Ok(fonts) = fonts {
            self.glyphs.set_fonts(fonts);
            if let Some(window) = &self.window {
                window.window.request_redraw();
            }
        }
    }
}
