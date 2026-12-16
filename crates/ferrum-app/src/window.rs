//! One window (`docs/09` §1): the `winit` window (client-drawn titlebar by default,
//! `FR-UI-012`; on macOS the transparent titlebar with the native traffic lights), its surface
//! and its [`WindowView`]; window events become UI events, and the window-level actions the UI
//! returns act on the window. It opens with the saved size and place (`window.toml`), fitted
//! inside the display that holds the saved place (else the primary one), and reports its size
//! and place as they change.

use std::sync::Arc;
use std::time::Instant;

use ferrum_config::{OptionAsAlt, Settings, WindowState as SavedWindow};
use ferrum_platform::present::{PresentError, Presented};
use ferrum_render::Glyphs;
use ferrum_ui::layout::{Platform, ResizeEdge, TitlebarStyle, WindowState};
use ferrum_ui::terminal::WindowFocus;
use ferrum_ui::widgets::{Click, PointerButton};
use ferrum_ui::{
    Action, ButtonState, CursorIcon, Keymap, Point, UiEvent, WheelDelta, WindowStyle, WindowView,
};
use winit::dpi::{PhysicalPosition, PhysicalSize};
use winit::event::{ElementState, Ime, Modifiers, MouseButton, MouseScrollDelta, WindowEvent};
use winit::event_loop::ActiveEventLoop;
use winit::window::{
    CursorIcon as WinitCursor, Fullscreen, ResizeDirection, Window, WindowAttributes,
};

use crate::ipc::Visibility;
use crate::keys::{self, KeyText};
use crate::paint::{FrameRetry, Presenter, ReleaseCheck};

mod placement;
use placement::placed;

/// The app name in the platform's window list.
const TITLE: &str = "Ferrum";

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
    /// sidebar create a project), with where, when the platform tells it.
    Dropped {
        /// What was dropped.
        path: std::path::PathBuf,
        /// Where, in physical pixels of the window.
        at: Option<Point>,
    },
    /// A normal (not maximized) window moved or was resized: logical size, outer position.
    Placed {
        /// Inner size in logical pixels.
        size: (f64, f64),
        /// Outer position in physical pixels of the desktop.
        position: Option<(i32, i32)>,
    },
}

/// A window and its UI.
pub(crate) struct AppWindow {
    pub(crate) window: Arc<Window>,
    pub(crate) presenter: Presenter,
    /// The frame waiting for a free buffer, if any.
    pub(crate) retry: FrameRetry,
    /// A spare buffer the compositor still read after the last frame, if any.
    pub(crate) release: ReleaseCheck,
    pub(crate) view: WindowView,
    modifiers: Modifiers,
    option_as_alt: OptionAsAlt,
    /// The view's shortcuts, to tell an Option chord from Option composing text (`keys`).
    shortcuts: Keymap,
    text: KeyText,
    pub(crate) visibility: Visibility,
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
        let window = Arc::new(event_loop.create_window(attributes)?);
        window.set_ime_allowed(true);
        let presenter = Presenter::new(&window)?;
        let mut this = Self {
            window,
            presenter,
            retry: FrameRetry::default(),
            release: ReleaseCheck::default(),
            view,
            modifiers: Modifiers::default(),
            option_as_alt: settings.terminal.option_as_alt,
            shortcuts,
            text: KeyText::default(),
            visibility: Visibility::Visible,
        };
        this.resized(this.window.inner_size(), glyphs, &mut Vec::new());
        Ok(this)
    }

    fn resized(&mut self, size: PhysicalSize<u32>, glyphs: &Glyphs, out: &mut Vec<Action>) {
        // Windows reports a minimized window with a small size, other platforms with 0×0.
        let minimized = self.window.is_minimized() == Some(true);
        let shown = size.width > 0 && size.height > 0 && !minimized;
        self.visibility = if shown { Visibility::Visible } else { Visibility::Hidden };
        if !shown {
            // Minimized: the surface is released, and the layout and the sessions keep their
            // size; a minimized layout would resize every attached session to a few cells and
            // reflow its history.
            self.presenter.release();
            self.retry.clear();
            self.release.clear();
            return;
        }
        self.presenter.resize((size.width, size.height));
        let scale_factor = self.window.scale_factor();
        self.view.handle(&UiEvent::Resized { size: (size.width, size.height), scale_factor }, out);
        let state = if self.window.is_maximized() || self.window.fullscreen().is_some() {
            WindowState::Maximized
        } else {
            WindowState::Normal
        };
        self.view.handle(&UiEvent::State(state), out);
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
        match self.presenter.present(&mut self.view, glyphs) {
            // The compositor still reads every buffer: the frame is asked again one display
            // interval later (the loop's deadline), the view keeping its changes.
            Presented::Busy => self.retry.busy(Instant::now(), self.presenter.refresh_interval()),
            // Spare buffers the compositor still reads are checked again (`check_release`).
            Presented::Shown | Presented::Unchanged => {
                self.retry.clear();
                self.release.clear();
                self.check_release();
            }
            // No buffer (hidden or not sized yet) is not a failure.
            Presented::Failed(PresentError::Empty) => self.retry.clear(),
            Presented::Failed(error) => {
                self.retry.clear();
                tracing::warn!(%error, "the frame could not be presented");
            }
        }
        if let Some(area) = self.view.ime_area() {
            let position = PhysicalPosition::new(area.x, area.y);
            self.window.set_ime_cursor_area(position, PhysicalSize::new(area.width, area.height));
        }
    }

    /// Lets the system discard the spare buffers the compositor let go; one still read is
    /// checked again one display interval later (a bounded tail after a frame, `AC-PERF-06`).
    pub(crate) fn check_release(&mut self) {
        let kept = self.presenter.release_spares();
        self.release.checked(kept, Instant::now(), self.presenter.refresh_interval());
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
            WindowEvent::Resized(size) => {
                let before = self.visibility;
                self.resized(*size, glyphs, out);
                if before != self.visibility {
                    return WindowChange::Visibility(self.visibility);
                }
                return self.placement();
            }
            WindowEvent::Moved(_) => return self.placement(),
            WindowEvent::ScaleFactorChanged { .. } => {
                self.resized(self.window.inner_size(), glyphs, out);
            }
            WindowEvent::Occluded(occluded) => {
                let seen = if *occluded { Visibility::Hidden } else { Visibility::Visible };
                return self.occlusion(seen, glyphs, out);
            }
            WindowEvent::DroppedFile(path) => {
                let at = drop_point(&self.window);
                return WindowChange::Dropped { path: path.clone(), at };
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
            other => self.input(other, out),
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
            Visibility::Hidden => {
                self.presenter.release();
                self.retry.clear();
                self.release.clear();
                self.visibility = Visibility::Hidden;
            }
            Visibility::Visible => {
                self.resized(self.window.inner_size(), glyphs, out);
                out.push(Action::Redraw);
            }
        }
        WindowChange::Visibility(self.visibility)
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
                let held = (self.modifiers, self.option_as_alt);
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

fn attributes(style: WindowStyle) -> WindowAttributes {
    let attributes = Window::default_attributes().with_title(TITLE);
    match (style.titlebar, style.platform) {
        (TitlebarStyle::Native, _) => attributes,
        (TitlebarStyle::Custom, Platform::Mac) => mac_titlebar(attributes),
        (TitlebarStyle::Custom, Platform::Other) => attributes.with_decorations(false),
    }
}

/// macOS keeps the native traffic lights over a transparent titlebar and a full-size content
/// view (`docs/11` §4.1).
#[cfg(target_os = "macos")]
fn mac_titlebar(attributes: WindowAttributes) -> WindowAttributes {
    use winit::platform::macos::WindowAttributesExtMacOS as _;
    attributes
        .with_titlebar_transparent(true)
        .with_fullsize_content_view(true)
        .with_title_hidden(true)
}

#[cfg(not(target_os = "macos"))]
fn mac_titlebar(attributes: WindowAttributes) -> WindowAttributes {
    attributes
}

fn direction(edge: ResizeEdge) -> ResizeDirection {
    match edge {
        ResizeEdge::North => ResizeDirection::North,
        ResizeEdge::South => ResizeDirection::South,
        ResizeEdge::East => ResizeDirection::East,
        ResizeEdge::West => ResizeDirection::West,
        ResizeEdge::NorthEast => ResizeDirection::NorthEast,
        ResizeEdge::NorthWest => ResizeDirection::NorthWest,
        ResizeEdge::SouthEast => ResizeDirection::SouthEast,
        ResizeEdge::SouthWest => ResizeDirection::SouthWest,
    }
}

fn cursor(icon: CursorIcon) -> WinitCursor {
    match icon {
        CursorIcon::Default => WinitCursor::Default,
        CursorIcon::Text => WinitCursor::Text,
        CursorIcon::Pointer => WinitCursor::Pointer,
        CursorIcon::Resize(ResizeEdge::North) => WinitCursor::NResize,
        CursorIcon::Resize(ResizeEdge::South) => WinitCursor::SResize,
        CursorIcon::Resize(ResizeEdge::East) => WinitCursor::EResize,
        CursorIcon::Resize(ResizeEdge::West) => WinitCursor::WResize,
        CursorIcon::Resize(ResizeEdge::NorthEast) => WinitCursor::NeResize,
        CursorIcon::Resize(ResizeEdge::NorthWest) => WinitCursor::NwResize,
        CursorIcon::Resize(ResizeEdge::SouthEast) => WinitCursor::SeResize,
        CursorIcon::Resize(ResizeEdge::SouthWest) => WinitCursor::SwResize,
    }
}

/// Where a drop happened in `window`, in physical pixels: `winit` reports a drop without its
/// place, so the pointer's place on the desktop is asked when the drop arrives
/// (`ferrum_platform::pointer`, `docs/14` Q-46) and the window's inner origin taken off. `None`
/// where the platform does not tell (Linux) or the pointer is outside the window.
fn drop_point(window: &Window) -> Option<Point> {
    use ferrum_platform::pointer::{PointerUnit, pointer_position};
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
