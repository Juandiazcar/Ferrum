//! One window (`docs/09` §1): the `winit` window (client-drawn titlebar by default,
//! `FR-UI-012`; on macOS the transparent titlebar with the native traffic lights), its surface
//! and its [`WindowView`]; window events become UI events, and the window-level actions the UI
//! returns act on the window. It opens with the saved size and place (`window.toml`), fitted
//! inside the display that holds the saved place (else the primary one), and reports its size
//! and place as they change.

use std::rc::Rc;
use std::time::{Duration, Instant};

use ferrum_config::{OptionAsAlt, Settings, WindowState as SavedWindow};
use ferrum_platform::present::{PresentError, Presented};
use ferrum_render::Glyphs;
use ferrum_ui::terminal::WindowFocus;
use ferrum_ui::widgets::{Click, PointerButton};
use ferrum_ui::{Action, ButtonState, Keymap, Point, UiEvent, WheelDelta, WindowStyle, WindowView};
use winit::dpi::{PhysicalPosition, PhysicalSize};
use winit::event::{ElementState, Ime, Modifiers, MouseButton, MouseScrollDelta, WindowEvent};
use winit::event_loop::ActiveEventLoop;
use winit::window::{Fullscreen, ImePurpose, UserAttentionType};

use crate::ipc::Visibility;
use crate::keys::{self, KeyText};
use crate::paint::{Brings, FrameRetry, Presenter, ReleaseCheck};

mod convert;
#[cfg(test)]
pub(crate) mod fakes;
mod native;
mod option;
mod placement;
mod title;
use convert::{attributes, cursor, direction, state_of};
use native::NativeWindow;
use placement::placed;

/// What a window event changed that the application follows.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum WindowChange {
    /// Nothing.
    None,
    /// The user asked to close the window.
    Close,
    /// The window was shown or hidden.
    Visibility(Visibility),
    /// The window got the keyboard focus.
    Focused,
    /// A file or folder was dropped on the window (`FR-PROJ-002`: folders dropped on the
    /// sidebar create a project); [`AppWindow::drop_point`] tells where.
    Dropped(std::path::PathBuf),
    /// A normal (not maximized) window moved or was resized: logical size, outer position.
    Placed {
        /// Inner size in logical pixels.
        size: (f64, f64),
        /// Outer position in physical pixels of the desktop.
        position: Option<(i32, i32)>,
    },
}

/// The display interval when nothing tells it: one frame of a 60 Hz display, the slowest common
/// refresh rate.
const FALLBACK_INTERVAL: Duration = Duration::from_micros(16_666);
/// The slowest rate taken for one of a display, in thousandths of a hertz: Windows tells 0 or 1 Hz
/// for "the default of the hardware".
const SLOWEST_RATE: u32 = 10_000;
/// How long a display interval is trusted: Wayland does not tell that the window is on another
/// monitor, and the user can change the rate of the one it is on.
const INTERVAL_TRUST: Duration = Duration::from_secs(1);

/// A window and its UI.
pub(crate) struct AppWindow {
    pub(crate) window: Rc<dyn NativeWindow>,
    /// The project in the title.
    project: Option<String>,
    pub(crate) presenter: Presenter,
    /// The frame waiting for a free buffer, if any.
    pub(crate) retry: FrameRetry,
    /// The refresh interval of the display it is on, and when that was asked.
    interval: Option<(Duration, Instant)>,
    /// A spare buffer the compositor still read after the last frame, if any.
    pub(crate) release: ReleaseCheck,
    pub(crate) view: WindowView,
    modifiers: Modifiers,
    option_as_alt: OptionAsAlt,
    /// The view's shortcuts, to tell an Option chord from Option composing text (`keys`).
    shortcuts: Keymap,
    text: KeyText,
    pub(crate) visibility: Visibility,
    /// The system did not tell that it was minimized ([`Self::find_minimized`]).
    is_quietly_minimized: bool,
}

impl AppWindow {
    /// Creates the window.
    ///
    /// # Errors
    /// The `winit` or window surface error.
    pub(crate) fn create(
        event_loop: &ActiveEventLoop,
        (style, settings, state): (WindowStyle, &Settings, &SavedWindow),
        (view, shortcuts): (WindowView, Keymap),
        glyphs: &Glyphs,
    ) -> anyhow::Result<Self> {
        let attributes = placed(event_loop, attributes(style), state);
        let window = Rc::new(event_loop.create_window(attributes)?);
        window.set_ime_allowed(true);
        window.set_ime_purpose(ImePurpose::Terminal);
        let presenter = Presenter::new(&window)?;
        let option = settings.terminal.option_as_alt;
        Ok(Self::over((window, presenter), option, (view, shortcuts), glyphs))
    }

    fn over(
        (window, presenter): (Rc<dyn NativeWindow>, Presenter),
        option_as_alt: OptionAsAlt,
        (view, shortcuts): (WindowView, Keymap),
        glyphs: &Glyphs,
    ) -> Self {
        let mut this = Self {
            window,
            project: None,
            presenter,
            retry: FrameRetry::default(),
            interval: None,
            release: ReleaseCheck::default(),
            view,
            modifiers: Modifiers::default(),
            option_as_alt,
            shortcuts,
            text: KeyText::default(),
            visibility: Visibility::Visible,
            is_quietly_minimized: false,
        };
        this.follow_option();
        this.resized(this.window.inner_size(), glyphs, &mut Vec::new());
        this
    }

    fn resized(&mut self, size: PhysicalSize<u32>, glyphs: &Glyphs, out: &mut Vec<Action>) {
        // Windows reports a minimized window with a small size, other platforms with 0×0.
        if self.window.is_minimized() == Some(true) {
            self.hide();
        } else {
            self.show(size, glyphs, out);
        }
    }

    /// The surface is released, and the layout and the sessions keep their size; a minimized layout
    /// would resize every attached session to a few cells and reflow its history.
    fn hide(&mut self) {
        self.visibility = Visibility::Hidden;
        self.presenter.release();
        self.retry.clear();
        self.release.clear();
    }

    fn show(&mut self, size: PhysicalSize<u32>, glyphs: &Glyphs, out: &mut Vec<Action>) {
        if size.width == 0 || size.height == 0 {
            return self.hide();
        }
        self.visibility = Visibility::Visible;
        self.is_quietly_minimized = false;
        self.presenter.resize((size.width, size.height));
        self.retry.forget_shown();
        self.interval = None; // it can be on another display
        let scale_factor = self.window.scale_factor();
        self.view.handle(&UiEvent::Resized { size: (size.width, size.height), scale_factor }, out);
        self.view.handle(&UiEvent::State(state_of(&*self.window)), out);
        if let Err(error) = self.view.prepare(glyphs, out) {
            tracing::warn!(%error, "the window cannot be laid out");
        }
    }

    /// Paints and presents a frame; then places the IME window at the cursor.
    pub(crate) fn redraw(&mut self, glyphs: &mut Glyphs, out: &mut Vec<Action>) {
        if let Err(error) = self.view.prepare(glyphs, out) {
            tracing::warn!(%error, "the window cannot be laid out");
            return;
        }
        let (begun, interval) = (Instant::now(), self.interval());
        match self.presenter.present(&mut self.view, glyphs) {
            // The compositor still reads every buffer: the frame is asked again one display
            // interval later (the loop's deadline), the view keeping its changes.
            Presented::Busy => self.retry.busy(Instant::now(), interval),
            // Spare buffers the compositor still reads are checked again (`check_release`).
            presented @ (Presented::Shown | Presented::Unchanged) => {
                match presented {
                    Presented::Shown => self.retry.shown(begun, interval),
                    _ => self.retry.clear(),
                }
                self.release.clear();
                self.check_release();
            }
            // No buffer (hidden or not sized yet) is not a failure.
            Presented::Failed(PresentError::Empty) => self.retry.clear(),
            Presented::Failed(error) => {
                self.retry.clear();
                self.view.frame_lost(); // it may have been painted
                tracing::warn!(%error, "the frame could not be presented");
            }
        }
        if let Some(area) = self.view.ime_area() {
            let position = PhysicalPosition::new(area.x, area.y);
            self.window.set_ime_cursor_area(position, PhysicalSize::new(area.width, area.height));
        }
    }

    /// Whether the next frame may be painted now; else its deadline is set
    /// ([`FrameRetry::has_turn`]).
    pub(crate) fn has_turn(&mut self) -> bool {
        let interval = self.interval();
        self.retry.has_turn(Instant::now(), interval)
    }

    /// The refresh interval of the display the window is on: what the presenter knows, else what
    /// the system tells of the monitor.
    pub(crate) fn interval(&mut self) -> Duration {
        self.interval_at(Instant::now())
    }

    /// The same at `now`: what was told a while before is asked again ([`INTERVAL_TRUST`]).
    pub(crate) fn interval_at(&mut self, now: Instant) -> Duration {
        if let Some((interval, asked)) = self.interval
            && now.saturating_duration_since(asked) < INTERVAL_TRUST
        {
            return interval;
        }
        let of_monitor = || {
            let rate = self.window.refresh_millihertz().filter(|rate| *rate >= SLOWEST_RATE)?;
            Some(Duration::from_secs(1_000) / rate)
        };
        let told = self.presenter.refresh_interval().or_else(of_monitor);
        // Whole microseconds, as the daemon counts its frames: with a longer interval the rows get
        // ahead of their turns, until one is lost.
        let whole = |told: Duration| Duration::new(told.as_secs(), told.subsec_micros() * 1_000);
        let interval = told.map_or(FALLBACK_INTERVAL, whole);
        self.interval = Some((interval, now));
        interval
    }

    /// Lets the system discard the spare buffers the compositor let go; one still read is
    /// checked again one display interval later (a bounded tail after a frame, `AC-PERF-06`).
    pub(crate) fn check_release(&mut self) {
        let kept = self.presenter.release_spares();
        let interval = self.interval();
        self.release.checked(kept, Instant::now(), interval);
    }

    /// Turns a window event into UI events; returns what the application must follow.
    pub(crate) fn event(
        &mut self,
        event: &WindowEvent,
        glyphs: &Glyphs,
        out: &mut Vec<Action>,
    ) -> WindowChange {
        match event {
            WindowEvent::CloseRequested => return WindowChange::Close,
            WindowEvent::Resized(_) | WindowEvent::ScaleFactorChanged { .. } => {
                let size = match event {
                    WindowEvent::Resized(size) => *size,
                    _ => self.window.inner_size(),
                };
                let before = self.visibility;
                self.resized(size, glyphs, out);
                if before != self.visibility {
                    return WindowChange::Visibility(self.visibility);
                }
                return self.placement();
            }
            WindowEvent::Moved(_) => {
                self.interval = None; // it can be on another display
                return self.placement();
            }
            WindowEvent::Occluded(occluded) => {
                let seen = if *occluded { Visibility::Hidden } else { Visibility::Visible };
                return self.occlusion(seen, glyphs, out);
            }
            WindowEvent::DroppedFile(path) => {
                return WindowChange::Dropped(path.clone());
            }
            WindowEvent::Focused(focused) => {
                if *focused && self.retry.woken() {
                    out.push(Action::Redraw); // the frame whose retries ran out
                }
                let focus = if *focused { WindowFocus::Focused } else { WindowFocus::Unfocused };
                self.view.handle(&UiEvent::Focus(focus), out);
                if *focused {
                    return WindowChange::Focused;
                }
            }
            other => {
                let before = out.len();
                self.input(other, out);
                if matches!(other, WindowEvent::KeyboardInput { .. } | WindowEvent::Ime(_))
                    && out.iter().skip(before).any(|action| matches!(action, Action::Redraw))
                {
                    self.retry.brings(Brings::Typed); // it never waits behind output
                }
                self.follow_option(); // the choice of a shortcut may have begun or ended
            }
        }
        WindowChange::None
    }

    /// Covered (`Hidden`) or uncovered: the surface is released while covered (`docs/03` §5).
    fn occlusion(
        &mut self,
        seen: Visibility,
        glyphs: &Glyphs,
        out: &mut Vec<Action>,
    ) -> WindowChange {
        match seen {
            Visibility::Hidden => self.hide(),
            Visibility::Visible => {
                // On X11 this comes before the window manager says that it is minimized no more.
                self.show(self.window.inner_size(), glyphs, out); // asks for a frame
            }
        }
        WindowChange::Visibility(self.visibility)
    }

    /// Hides the window if it was minimized without a word: on X11 `winit` tells of a covered
    /// window only. Asked when a timer that repeats is due, which is what must not go on.
    pub(crate) fn find_minimized(&mut self) -> WindowChange {
        if self.visibility == Visibility::Hidden || self.window.is_minimized() != Some(true) {
            return WindowChange::None;
        }
        self.hide();
        self.is_quietly_minimized = true;
        WindowChange::Visibility(self.visibility)
    }

    /// Shows a window that [`Self::find_minimized`] hid when it gets the keyboard, or when the
    /// system asks for a frame and it is minimized no more: a window manager that keeps minimized
    /// windows mapped tells nothing else.
    pub(crate) fn find_restored(
        &mut self,
        event: &WindowEvent,
        glyphs: &Glyphs,
        out: &mut Vec<Action>,
    ) -> WindowChange {
        // First: on X11 `is_minimized` waits for the server and allocates, and each frame gets here.
        if !self.is_quietly_minimized {
            return WindowChange::None;
        }
        let is_back = match event {
            WindowEvent::Focused(true) => true, // it can come before the manager says so
            WindowEvent::RedrawRequested => self.window.is_minimized() != Some(true),
            _ => false,
        };
        if is_back {
            return self.occlusion(Visibility::Visible, glyphs, out);
        }
        WindowChange::None
    }

    /// The size and place of a normal window, for `window.toml`.
    fn placement(&self) -> WindowChange {
        let window = &self.window;
        if window.is_maximized()
            || window.fullscreen().is_some()
            || window.is_minimized() == Some(true)
        {
            return WindowChange::None;
        }
        let size = window.inner_size().to_logical::<f64>(window.scale_factor());
        let position = window.outer_position().ok().map(|at| (at.x, at.y));
        WindowChange::Placed { size: (size.width, size.height), position }
    }

    /// Keyboard, IME and pointer events.
    fn input(&mut self, event: &WindowEvent, out: &mut Vec<Action>) {
        match event {
            WindowEvent::ModifiersChanged(modifiers) => {
                self.modifiers = *modifiers;
                self.view.handle(&UiEvent::Modifiers(keys::modifiers(modifiers.state())), out);
            }
            WindowEvent::KeyboardInput { event, is_synthetic: false, .. } => {
                let held = (self.modifiers, self.option());
                if let Some(key) = keys::convert(event, held, &self.shortcuts, &mut self.text) {
                    self.view.handle(&UiEvent::Key(key), out);
                }
            }
            WindowEvent::Ime(ime) => match ime {
                Ime::Preedit(text, _) => self.view.handle(&UiEvent::Preedit(text), out),
                Ime::Commit(text) => self.view.handle(&UiEvent::Commit(text), out),
                Ime::Disabled => self.view.handle(&UiEvent::Preedit(""), out),
                Ime::Enabled => {}
            },
            WindowEvent::CursorMoved { position, .. } => {
                let point = Point::from_f64(position.x, position.y);
                self.view.handle(&UiEvent::PointerMoved(point), out);
            }
            WindowEvent::CursorLeft { .. } => self.view.handle(&UiEvent::PointerLeft, out),
            WindowEvent::MouseInput { state, button, .. } => self.mouse_input(*state, *button, out),
            WindowEvent::MouseWheel { delta, .. } => {
                let delta = match delta {
                    MouseScrollDelta::LineDelta(_, lines) => WheelDelta::Lines(*lines),
                    MouseScrollDelta::PixelDelta(pixels) => WheelDelta::Pixels(pixels.y),
                };
                self.view.handle(&UiEvent::Wheel(delta), out);
            }
            _ => {}
        }
    }

    fn mouse_input(&mut self, state: ElementState, button: MouseButton, out: &mut Vec<Action>) {
        let button = match button {
            MouseButton::Left => PointerButton::Left,
            MouseButton::Middle => PointerButton::Middle,
            MouseButton::Right => PointerButton::Right,
            _ => return,
        };
        let state = match state {
            ElementState::Pressed => ButtonState::Pressed,
            ElementState::Released => ButtonState::Released,
        };
        let point = self.pointer().unwrap_or_default();
        self.view.handle(&UiEvent::Button(Click { button, point, at: Instant::now() }, state), out);
    }

    fn pointer(&self) -> Option<Point> {
        self.view.pointer()
    }

    /// Performs a window-level action; returns the actions it does not handle.
    pub(crate) fn act(&mut self, action: Action) -> Option<Action> {
        let window = &self.window;
        match action {
            Action::Minimize => window.set_minimized(true),
            Action::ToggleMaximize => window.set_maximized(!window.is_maximized()),
            Action::DragWindow => log_drag(window.drag_window()),
            Action::ResizeWindow(edge) => log_drag(window.drag_resize_window(direction(edge))),
            Action::WindowMenu(point) => {
                window.show_window_menu(PhysicalPosition::new(point.x, point.y));
            }
            Action::SetCursor(icon) => window.set_cursor(cursor(icon)),
            Action::Redraw => window.request_redraw(),
            other => return Some(other),
        }
        None
    }

    /// Brings the window to the front, out of the Dock or taskbar if it is there.
    pub(crate) fn raise(&self) {
        if self.window.is_minimized() == Some(true) {
            self.window.set_minimized(false);
        }
        self.window.focus_window();
        #[cfg(target_os = "linux")]
        {
            use winit::raw_window_handle::{HasDisplayHandle as _, RawDisplayHandle};
            // Wayland gives no window the focus because it asks: the compositor is asked to show
            // that this one wants it.
            if let Ok(display) = self.window.display_handle()
                && matches!(display.as_raw(), RawDisplayHandle::Wayland(_))
            {
                self.window.request_user_attention(Some(UserAttentionType::Informational));
            }
        }
    }

    /// The sound and the call for attention of a bell, as `terminal` asks for them.
    pub(crate) fn ring(&self, terminal: &ferrum_config::Terminal) {
        use winit::raw_window_handle::HasDisplayHandle as _;
        if terminal.bell == ferrum_config::Bell::Audible
            && let Ok(display) = self.window.display_handle()
            && !ferrum_platform::bell::ring(display.as_raw())
        {
            tracing::debug!("this system has no alert sound to ask for");
        }
        if terminal.bell_urgency_hint && !self.window.has_focus() {
            self.window.request_user_attention(Some(UserAttentionType::Informational));
        }
    }

    /// Where a drop that just arrived happened, in physical pixels of the window: `winit` reports
    /// a drop without its place, so the pointer's is asked (`ferrum_platform::pointer`, `docs/14`
    /// Q-46). X11's server tells it in the window; macOS and Windows tell it on the desktop, and
    /// the window's inner origin is taken off. `None` where the platform does not tell (Wayland)
    /// or the pointer is outside the window.
    pub(crate) fn drop_point(&self) -> Option<Point> {
        use ferrum_platform::pointer::{PointerUnit, pointer_in_window, pointer_position};
        use winit::raw_window_handle::{HasDisplayHandle as _, HasWindowHandle as _};
        let window = &self.window;
        if let (Ok(display), Ok(handle)) = (window.display_handle(), window.window_handle())
            && let Some((x, y)) = pointer_in_window(display.as_raw(), handle.as_raw())
        {
            return Some(Point::new(u32::try_from(x).ok()?, u32::try_from(y).ok()?));
        }
        let pointer = pointer_position()?;
        let origin = window.inner_position().ok()?;
        let scale = match pointer.unit {
            PointerUnit::Points => window.scale_factor(),
            PointerUnit::Pixels => 1.0,
        };
        let x = pointer.x.mul_add(scale, -f64::from(origin.x));
        let y = pointer.y.mul_add(scale, -f64::from(origin.y));
        let inside = |value: f64| (0.0..f64::from(u32::MAX)).contains(&value);
        // INVARIANT: both are in `0..u32::MAX` (checked), so the casts keep them.
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss, reason = "range checked")]
        (inside(x) && inside(y)).then(|| Point::new(x as u32, y as u32))
    }

    /// Enters or leaves borderless fullscreen (`docs/09` §7).
    pub(crate) fn toggle_fullscreen(&self) {
        let next = if self.window.fullscreen().is_some() {
            None
        } else {
            Some(Fullscreen::Borderless(None))
        };
        self.window.set_fullscreen(next);
    }
}

fn log_drag(result: Result<(), winit::error::ExternalError>) {
    if let Err(error) = result {
        tracing::debug!(%error, "the window manager refused a client-side move or resize");
    }
}
