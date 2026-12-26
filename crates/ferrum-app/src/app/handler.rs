//! The event loop's callbacks: the first window is created on resume, the IPC thread's events and
//! the windows' events are handled, the actions they produce are run, and the loop's deadlines are
//! those of [`App::timers`], each armed only while something waits for it (`NFR-PERF-06`).

use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use ferrum_config::WindowState;
use ferrum_platform::memory::{MemoryRelease as _, SystemMemory};
use ferrum_ui::layout::Platform;
use ferrum_ui::{Action, Keymap, WindowView};
use winit::application::ApplicationHandler;
use winit::event::{StartCause, WindowEvent};
use winit::event_loop::{ActiveEventLoop, ControlFlow};
use winit::window::WindowId;

use super::{App, UserEvent};
use crate::ipc::Visibility;
use crate::paint::Brings;
use crate::script::Stage;
use crate::window::{AppWindow, WindowChange};

impl ApplicationHandler<UserEvent> for App {
    fn new_events(&mut self, event_loop: &ActiveEventLoop, cause: StartCause) {
        let StartCause::ResumeTimeReached { .. } = cause else { return };
        let now = Instant::now();
        self.each_window(&mut |app| app.wake_up(now));
        self.end_the_rest(now);
        if self.release.take_due(now) {
            SystemMemory.release();
        }
        if self.has_actions() || self.has_left() {
            self.run_actions(event_loop); // a blink alone is a frame
        }
        self.run_script(event_loop);
    }

    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if self.window.is_some() {
            return;
        }
        #[cfg(target_os = "macos")]
        {
            use winit::platform::macos::ActiveEventLoopExtMacOS as _;
            // Two projects are two windows (`FR-UI-018`), also in fullscreen, never tabs.
            event_loop.set_allows_automatic_window_tabbing(false);
        }
        if !self.waits_for_frames(event_loop) {
            self.open_first_window(event_loop);
        }
    }

    fn user_event(&mut self, event_loop: &ActiveEventLoop, event: UserEvent) {
        if !matches!(event, UserEvent::Memory(_)) {
            self.release.worked(Instant::now()); // all but the meter's reading, which repeats
        }
        match event {
            UserEvent::Connected { daemon_pid, link } => {
                (self.daemon_pid, self.link) = (Some(daemon_pid), Some(link));
            }
            UserEvent::Daemon(message) if self.sampling() => self.held.push(*message),
            UserEvent::Daemon(message) => self.daemon_message(&message),
            UserEvent::Disconnected => self.disconnected(),
            UserEvent::Memory(bytes) => {
                self.extras.memory = Some(bytes);
                self.each_window(&mut Self::refresh_meter);
            }
            UserEvent::Branch { dir, branch } => self.branch_read(&dir, branch.as_ref()),
            UserEvent::Fonts(system) => self.system_fonts(*system),
            UserEvent::Sampled(stage) => self.sampled(stage, event_loop),
            UserEvent::Inspected(results) => self.each_window(&mut |app| {
                if let Some(window) = &mut app.window {
                    window.view.paths_inspected(&results);
                    window.window.request_redraw();
                }
            }),
            UserEvent::Branches(read) => {
                self.state.set_branches(read);
                self.each_window(&mut Self::refresh_model);
            }
            UserEvent::Picked { token, picked } => self.picked(token, picked),
            UserEvent::Pasted { token, pasted } => self.pasted(token, pasted),
            UserEvent::ClipboardFailed => self.clipboard_failed(),
            UserEvent::LaunchFailed => self.launch_failed(),
            UserEvent::Settings(answer) => self.settings_answer(answer),
            UserEvent::Frames(frames) => self.frames_told(frames, event_loop),
            #[cfg(target_os = "macos")]
            UserEvent::Menu(item) => {
                use winit::platform::macos::ActiveEventLoopExtMacOS as _;
                match item {
                    crate::menu::Item::Hide => event_loop.hide_application(),
                    crate::menu::Item::HideOthers => event_loop.hide_other_applications(),
                    item => self.menu_item(item),
                }
            }
        }
        self.run_actions(event_loop);
        self.run_script(event_loop);
    }

    fn window_event(&mut self, event_loop: &ActiveEventLoop, id: WindowId, event: WindowEvent) {
        if !self.deliver(id, &event) {
            return; // the events of a window that closed or was made again are over
        }
        if frees_memory(&event) {
            self.release.worked(Instant::now());
        }
        self.run_actions(event_loop);
        self.run_script(event_loop);
    }

    fn exiting(&mut self, _event_loop: &ActiveEventLoop) {
        #[cfg(target_os = "macos")]
        self.desktop.secure.input.release();
        self.wrap_up(); // on macOS *Quit* in the Dock ends the process right after this
    }

    fn about_to_wait(&mut self, event_loop: &ActiveEventLoop) {
        #[cfg(target_os = "macos")]
        if self.desktop.menu.show() == crate::menu::Made::Now {
            self.settle_menu(); // its items say at once what can be done
        }
        self.take_all_drops();
        // Settling the windows can ask for images: nothing is left undone while the loop sleeps.
        while self.has_actions() {
            self.run_actions(event_loop);
        }
        self.each_window(&mut Self::arm_blink);
        event_loop.set_control_flow(control_flow(self.timers()));
    }
}

/// Whether what `event` does can free much: close a window or the settings, change the size of the
/// text. All of it starts with one of these, never with a frame or a moving pointer.
fn frees_memory(event: &WindowEvent) -> bool {
    matches!(
        event,
        WindowEvent::CloseRequested
            | WindowEvent::KeyboardInput { .. }
            | WindowEvent::MouseInput { .. }
            | WindowEvent::Resized(_)
            | WindowEvent::ScaleFactorChanged { .. }
            | WindowEvent::Occluded(_)
    )
}

/// How long the loop sleeps: until the earliest of `timers`, or with none, until an event arrives
/// (`NFR-PERF-06`: an idle app has no wake-ups).
fn control_flow(timers: impl Iterator<Item = Instant>) -> ControlFlow {
    timers.min().map_or(ControlFlow::Wait, ControlFlow::WaitUntil)
}

/// When the cursor blinks next, if it does every `blink`: at `armed` when that is set. Nobody sees
/// it in a hidden window, which can keep the keyboard (a locked screen, another desktop).
fn next_blink(
    seen: Visibility,
    blink: Option<Duration>,
    armed: Option<Instant>,
) -> Option<Instant> {
    let after = blink.filter(|_| seen == Visibility::Visible)?;
    Some(armed.unwrap_or_else(|| Instant::now() + after))
}

impl App {
    pub(super) fn arm_blink(&mut self) {
        self.next_blink = self.window.as_ref().and_then(|window| {
            next_blink(window.visibility, window.view.cursor_blink(), self.next_blink)
        });
    }

    /// Does what is due at `now` in the window in hand.
    pub(super) fn wake_up(&mut self, now: Instant) {
        let repeats = [self.next_blink, self.pending.spinner_at];
        if repeats.into_iter().flatten().any(|at| at <= now)
            && let Some(window) = &mut self.window
        {
            let change = window.find_minimized();
            self.window_changed(change);
            self.arm_blink(); // not at all when it is
        }
        self.show_due_tooltip(now);
        let view = self.window.as_mut().map(|window| &mut window.view);
        super::commands::step_animation(&mut self.pending, view, now, &mut self.actions);
        if self.next_blink.take_if(|at| *at <= now).is_some()
            && let Some(window) = &mut self.window
            && window.view.blink()
        {
            window.window.request_redraw();
        }
        if self.pending.auto_scroll_at.take_if(|at| *at <= now).is_some()
            && let Some(window) = &mut self.window
        {
            window.view.auto_scroll(&mut self.actions);
        }
        let view = self.window.as_mut().map(|window| &mut window.view);
        super::search::wake_window(&mut self.pending, view, now, &mut self.actions);
        if self.window.as_mut().is_some_and(|window| window.retry.due(now)) {
            self.paint(); // the frame that waited for its turn or a free buffer
        }
        if let Some(window) = &mut self.window
            && window.release.due(now)
        {
            window.check_release(); // a spare buffer the compositor still read
        }
    }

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

    /// An event of the window in hand.
    pub(super) fn own_event(&mut self, event: &WindowEvent) {
        let Some(window) = &mut self.window else { return };
        let restored = window.find_restored(event, &self.glyphs, &mut self.actions);
        if let WindowEvent::RedrawRequested = event {
            self.window_changed(restored);
            let has_turn = |window: &mut AppWindow| {
                window.retry.brings(Brings::Other);
                window.has_turn()
            };
            if self.window.as_mut().is_some_and(has_turn) {
                self.paint();
            }
            return;
        }
        let change = window.event(event, &self.glyphs, &mut self.actions);
        self.window_changed(restored);
        self.window_changed(change);
    }

    /// Hands the window in hand the paths dropped on it in this turn.
    pub(super) fn take_drops(&mut self) {
        if let Some((paths, at)) = self.clip.take_drops()
            && let Some(window) = &mut self.window
        {
            window.view.drop_paths(&paths, at, &mut self.actions);
            window.window.request_redraw();
        }
    }

    /// Creates the window in hand (after the script's `BeforeWindow` sample, when a script runs).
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
                self.tell_updated();
                self.script_stage(Stage::WindowCreated);
                self.tell_kept_sessions();
            }
            Err(error) => {
                tracing::error!(%error, "the window could not be created");
                self.is_closed = true;
                if self.is_last_window() {
                    event_loop.exit();
                }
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
        self.state.freeze();
        (self.link, self.protocol_minor) = (None, None);
        if self.extras.refused.is_none() {
            self.daemon_pid = None; // a refusing daemon's pid stays, for its restart
        }
        self.each_window(&mut |app| {
            app.pending.reset();
            app.clipboard_disconnected();
            if let Some(window) = &mut app.window {
                window.view.disconnected();
            }
            app.refresh_model();
        });
    }

    /// Follows what happened to the window: closing, visibility (the meter), focus (the branch
    /// and the working directory are read again, `FR-PROJ-004`), its size and place (`window.toml`).
    fn window_changed(&mut self, change: WindowChange) {
        match change {
            WindowChange::Close => self.actions.push(Action::CloseWindow), // run next
            WindowChange::Visibility(seen) => {
                self.tell_visibility();
                self.pace_dots(seen);
            }
            WindowChange::Focused => {
                self.check_when_due();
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
    use ferrum_config::{Keybindings, Settings};
    use ferrum_ui::layout::TitlebarStyle;
    use ferrum_ui::terminal::WindowFocus;
    use ferrum_ui::{Theme, UiEvent, WindowStyle};

    use super::*;

    #[test]
    fn what_a_person_does_arms_the_release_and_a_frame_does_not() {
        let device_id = winit::event::DeviceId::dummy();
        let (state, button) =
            (winit::event::ElementState::Released, winit::event::MouseButton::Left);
        assert!(frees_memory(&WindowEvent::CloseRequested));
        assert!(frees_memory(&WindowEvent::MouseInput { device_id, state, button }));
        assert!(!frees_memory(&WindowEvent::RedrawRequested));
        let position = winit::dpi::PhysicalPosition::new(1.0, 1.0);
        assert!(!frees_memory(&WindowEvent::CursorMoved { device_id, position }));
    }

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
        let blink = Some(Duration::from_millis(500));
        let at = Instant::now() + Duration::from_millis(1);
        for armed in [None, Some(at)] {
            assert_eq!(next_blink(Visibility::Hidden, blink, armed), None, "nor while hidden");
        }
        assert!(next_blink(Visibility::Visible, blink, None).is_some_and(|next| next > at));
        assert_eq!(next_blink(Visibility::Visible, blink, Some(at)), Some(at), "not put off");
        assert_eq!(next_blink(Visibility::Visible, None, Some(at)), None);
        assert_eq!(control_flow([at].into_iter()), ControlFlow::WaitUntil(at));
    }
}
