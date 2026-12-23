//! The event loop's callbacks: the window is created on resume, the IPC thread's events and the
//! window's events are handled, the actions they produce are run, and the loop's deadlines are
//! those of [`App::timers`], each armed only while something waits for it (`NFR-PERF-06`).

use std::time::{Instant, SystemTime, UNIX_EPOCH};

use ferrum_config::WindowState;
use ferrum_ui::layout::Platform;
use ferrum_ui::{Keymap, WindowView};
use winit::application::ApplicationHandler;
use winit::event::{StartCause, WindowEvent};
use winit::event_loop::{ActiveEventLoop, ControlFlow};
use winit::window::WindowId;

use super::{App, UserEvent};
use crate::script::Stage;
use crate::window::{AppWindow, WindowChange};

impl ApplicationHandler<UserEvent> for App {
    fn new_events(&mut self, event_loop: &ActiveEventLoop, cause: StartCause) {
        let StartCause::ResumeTimeReached { .. } = cause else { return };
        let now = Instant::now();
        self.show_due_tooltip(now);
        let view = self.window.as_mut().map(|window| &mut window.view);
        if super::commands::step_animation(&mut self.pending, view, now, &mut self.actions) {
            self.run_actions(event_loop);
        }
        if self.next_blink.is_some_and(|at| at <= now) {
            self.next_blink = None;
            if let Some(window) = &mut self.window
                && window.view.blink()
            {
                window.window.request_redraw();
            }
        }
        if self.pending.auto_scroll_at.is_some_and(|at| at <= now) {
            self.pending.auto_scroll_at = None;
            if let Some(window) = &mut self.window {
                window.view.auto_scroll(&mut self.actions);
            }
            self.run_actions(event_loop);
        }
        let view = self.window.as_mut().map(|window| &mut window.view);
        if super::search::wake_window(&mut self.pending, view, now, &mut self.actions) {
            self.run_actions(event_loop);
        }
        if self.window.as_mut().is_some_and(|window| window.retry.due(now)) {
            self.paint(); // the frame that waited for a free buffer
        }
        if let Some(window) = &mut self.window
            && window.release.due(now)
        {
            window.check_release(); // a spare buffer the compositor still read
        }
        self.run_script(event_loop);
    }

    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if self.window.is_some() {
            return;
        }
        self.script_stage(Stage::BeforeWindow);
        if !self.sampling() {
            self.open_window(event_loop);
        }
    }

    fn user_event(&mut self, event_loop: &ActiveEventLoop, event: UserEvent) {
        match event {
            UserEvent::Connected { daemon_pid, link } => {
                (self.daemon_pid, self.link) = (Some(daemon_pid), Some(link));
            }
            UserEvent::Daemon(message) if self.sampling() => self.held.push(*message),
            UserEvent::Daemon(message) => self.daemon_message(&message),
            UserEvent::Disconnected => self.disconnected(),
            UserEvent::Memory(bytes) => {
                self.extras.memory = Some(bytes);
                self.refresh_model();
            }
            UserEvent::Branch { dir, branch } => {
                // A reply for a session no longer focused is stale.
                let current = self.focused.and_then(|session| self.state.branch_dir(session));
                if current.is_some_and(|current| current == dir) {
                    self.extras.branch = branch;
                    self.refresh_model();
                }
            }
            UserEvent::Fonts(system) => self.system_fonts(*system),
            UserEvent::Sampled(stage) => self.sampled(stage, event_loop),
            UserEvent::Inspected(results) => {
                if let Some(window) = &mut self.window {
                    window.view.paths_inspected(&results);
                    window.window.request_redraw();
                }
            }
            UserEvent::Branches(read) => {
                self.state.set_branches(read);
                self.refresh_model();
            }
            UserEvent::Picked { token, picked } => self.picked(token, picked),
            UserEvent::Pasted { token, pasted } => self.pasted(token, pasted),
            UserEvent::ClipboardFailed => self.clipboard_failed(),
            UserEvent::LaunchFailed => self.launch_failed(),
            UserEvent::Settings(answer) => self.settings_answer(answer),
        }
        self.run_actions(event_loop);
        self.run_script(event_loop);
    }

    fn window_event(&mut self, event_loop: &ActiveEventLoop, id: WindowId, event: WindowEvent) {
        // The events of a window made again (`settle_window`) are over.
        let Some(window) = self.window.as_mut().filter(|w| w.window.id() == id) else { return };
        if let WindowEvent::RedrawRequested = event {
            self.paint();
        } else {
            let change = window.event(&event, &self.glyphs, &mut self.actions);
            self.window_changed(event_loop, change);
        }
        self.run_actions(event_loop);
        self.run_script(event_loop);
    }

    fn about_to_wait(&mut self, event_loop: &ActiveEventLoop) {
        if let Some((paths, at)) = self.clip.take_drops()
            && let Some(window) = &mut self.window
        {
            window.view.drop_paths(&paths, at, &mut self.actions);
            window.window.request_redraw();
            self.run_actions(event_loop);
        }
        let interval = self.window.as_ref().and_then(|window| window.view.cursor_blink());
        if let Some(interval) = interval {
            self.next_blink.get_or_insert_with(|| Instant::now() + interval);
        } else {
            self.next_blink = None;
        }
        event_loop.set_control_flow(control_flow(self.timers()));
    }
}

/// How long the loop sleeps: until the earliest of `timers`, or with none, until an event arrives
/// (`NFR-PERF-06`: an idle app has no wake-ups).
fn control_flow(timers: impl Iterator<Item = Instant>) -> ControlFlow {
    timers.min().map_or(ControlFlow::Wait, ControlFlow::WaitUntil)
}

impl App {
    fn show_due_tooltip(&mut self, now: Instant) {
        if self.pending.tooltip_at.take_if(|at| *at <= now).is_none() {
            return;
        }
        let unix = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_secs();
        if let Some(window) = &mut self.window
            && window.view.timer(unix)
        {
            window.window.request_redraw();
        }
    }

    /// The wake-ups armed: the cursor blink (only while the cursor blinks in a focused window), a
    /// test script's pacing, the sidebar tooltip's delay, a frame waiting for a free buffer, the
    /// window's animation step, a selection drag's auto-scroll step, an open search's refresh and
    /// the scrollbars' marks and end, and the visual bell's end.
    fn timers(&self) -> impl Iterator<Item = Instant> {
        let script = self.script.as_ref().and_then(|script| script.resume_at);
        let retry = self.window.as_ref().and_then(|window| window.retry.deadline());
        // A spare buffer still read after a frame (a bounded tail, never at rest).
        let release = self.window.as_ref().and_then(|window| window.release.deadline());
        let pending = &self.pending;
        let window = [
            self.next_blink,
            pending.tooltip_at,
            retry,
            pending.animation_at,
            pending.auto_scroll_at,
            pending.search_at,
            pending.marks_at,
            pending.scrollbar_at,
            pending.bell_at,
        ];
        window.into_iter().chain([release, script]).flatten()
    }

    /// Creates the window (after the script's `BeforeWindow` sample, when a script runs).
    pub(super) fn open_window(&mut self, event_loop: &ActiveEventLoop) {
        let keymap = Keymap::new(Platform::current(), &self.keybindings);
        let mut view =
            WindowView::new(self.style(), &self.settings, self.theme.clone(), keymap.clone());
        if let Some(width) = self.window_state.sidebar_width {
            view.set_sidebar_width(u32::from(width.get()));
        }
        view.set_home(std::env::home_dir().unwrap_or_default());
        if let Some(minor) = self.protocol_minor {
            view.set_protocol_minor(minor);
        }
        let setup = (self.style(), &self.settings, &self.window_state);
        match AppWindow::create(event_loop, setup, (view, keymap), &self.glyphs) {
            Ok(window) => {
                self.window = Some(window);
                self.script_stage(Stage::WindowCreated);
            }
            Err(error) => {
                tracing::error!(%error, "the window could not be created");
                event_loop.exit();
            }
        }
        self.refresh_model();
    }

    /// Paints and presents a frame; asks for the system fonts when a character needs them.
    pub(super) fn paint(&mut self) {
        if self.sampling() {
            return; // painted once the sample is taken (`sampled`)
        }
        let Some(window) = &mut self.window else { return };
        window.redraw(&mut self.glyphs, &mut self.actions);
        if self.glyphs.wants_system_fonts() && !self.has_system_fonts {
            self.has_system_fonts = true;
            self.ipc.scan_fonts();
        }
        self.frame_presented();
    }

    pub(super) fn disconnected(&mut self) {
        self.held.clear(); // messages of the connection that ended
        self.state.clear();
        (self.link, self.focused) = (None, None);
        self.protocol_minor = None;
        self.pending.reset();
        self.clipboard_disconnected();
        if self.extras.refused.is_none() {
            self.daemon_pid = None; // a refusing daemon's pid stays, for its restart
        }
        self.refresh_model(); // no session focused: the panes go
    }

    /// Follows what happened to the window: closing, visibility (the meter), focus (the branch
    /// and the working directory are read again, `FR-PROJ-004`), its size and place (`window.toml`).
    fn window_changed(&mut self, event_loop: &ActiveEventLoop, change: WindowChange) {
        match change {
            WindowChange::Close => event_loop.exit(),
            WindowChange::Visibility(visibility) => self.ipc.set_visibility(visibility),
            WindowChange::Focused => {
                self.refresh_cwd();
                self.request_branch();
                self.state.forget_branches();
                self.read_branches();
            }
            WindowChange::Placed { size, position } => {
                let sidebar = self.window_state.sidebar_width.map(|width| u32::from(width.get()));
                self.window_state = WindowState::new(size, position, sidebar);
            }
            // The paths of one drop arrive one event each: they are taken together once the
            // events of this turn are handled (`about_to_wait`), so a pane gets them pasted
            // as one line separated by spaces (`docs/09` §5).
            WindowChange::Dropped(path) => {
                let window = self.window.as_ref();
                self.clip.drop_path(path, || window?.drop_point());
            }
            WindowChange::None => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use ferrum_config::{Keybindings, Settings};
    use ferrum_ui::layout::TitlebarStyle;
    use ferrum_ui::terminal::WindowFocus;
    use ferrum_ui::{Theme, UiEvent, WindowStyle};

    use super::*;

    #[test]
    fn an_unfocused_idle_window_waits_for_events_only() {
        let style = WindowStyle { platform: Platform::current(), titlebar: TitlebarStyle::Custom };
        let keymap = Keymap::new(Platform::current(), &Keybindings::default());
        let theme = Theme::ferrum_dark().unwrap();
        let mut view = WindowView::new(style, &Settings::default(), theme, keymap);
        view.handle(&UiEvent::Focus(WindowFocus::Unfocused), &mut Vec::new());
        assert_eq!(view.cursor_blink(), None, "no blink timer while unfocused");
        assert_eq!(
            control_flow(view.cursor_blink().map(|_| Instant::now()).into_iter()),
            ControlFlow::Wait
        );
        let at = Instant::now() + Duration::from_millis(1);
        assert_eq!(control_flow([at].into_iter()), ControlFlow::WaitUntil(at));
    }
}
