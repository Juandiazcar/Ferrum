//! The window's events (converted from the windowing system by `ferrum-app`) and how they reach
//! the widgets: pointer events by region (resize edges first), keys through the keymap and then
//! to the terminal, IME and focus to the terminal.

use super::{Capture, PassThrough, WindowView};
use crate::action::{Action, Command, CursorIcon};
use crate::draw::TextSize;
use crate::geometry::{Point, Scale};
use crate::input::{KeyEvent, Modifiers, MouseAction, ScrollDirection};
use crate::layout::{self, ResizeEdge, SidebarMode, WindowState};
use crate::strings;
use crate::terminal::WindowFocus;
use crate::widgets::sidebar::row_height;
use crate::widgets::{Click, PointerButton};

/// Pressed or released.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ButtonState {
    /// Went down.
    Pressed,
    /// Went up.
    Released,
}

/// How far the wheel turned.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum WheelDelta {
    /// Notches (mouse wheels); positive is up.
    Lines(f32),
    /// Pixels (touchpads); positive is up.
    Pixels(f64),
}

/// A window event.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum UiEvent<'a> {
    /// The window's size (physical pixels) or `HiDPI` factor changed.
    Resized {
        /// Size in physical pixels.
        size: (u32, u32),
        /// `HiDPI` factor.
        scale_factor: f64,
    },
    /// Maximized/fullscreen or normal.
    State(WindowState),
    /// The pointer moved.
    PointerMoved(Point),
    /// The pointer left the window.
    PointerLeft,
    /// A button went down or up.
    Button(Click, ButtonState),
    /// The wheel turned.
    Wheel(WheelDelta),
    /// A key.
    Key(KeyEvent<'a>),
    /// The held modifiers changed.
    Modifiers(Modifiers),
    /// The IME composition changed (empty: ended).
    Preedit(&'a str),
    /// The IME committed text.
    Commit(&'a str),
    /// The window gained or lost focus.
    Focus(WindowFocus),
}

impl WindowView {
    /// Handles `event`, pushing the actions for `ferrum-app` into `out`.
    pub fn handle(&mut self, event: &UiEvent<'_>, out: &mut Vec<Action>) {
        match *event {
            UiEvent::Resized { size, scale_factor } => {
                self.spec.size = size;
                self.spec.scale = Scale::of_window(scale_factor, self.settings.ui_scale);
                self.relayout();
                out.push(Action::Redraw);
            }
            UiEvent::State(state) => {
                self.spec.state = state;
                out.push(Action::Redraw);
            }
            UiEvent::PointerMoved(point) => self.pointer_moved(point, out),
            UiEvent::PointerLeft => {
                self.pointer = None;
                self.unhover_others(None);
                self.hover_divider(None, out);
                if self.titlebar.hover(None, out) | self.sidebar.hover(None, out) {
                    out.push(Action::Redraw);
                }
            }
            UiEvent::Button(click, ButtonState::Pressed) => self.pressed(click, out),
            UiEvent::Button(click, ButtonState::Released) => self.released(click, out),
            UiEvent::Wheel(delta) => self.wheel(delta, out),
            UiEvent::Key(key) => self.key(&key, out),
            UiEvent::Modifiers(modifiers) => {
                self.modifiers = modifiers;
                self.link_modifiers_changed(out);
            }
            UiEvent::Preedit(text) => self.preedit(text, out),
            UiEvent::Commit(text) => self.commit(text, out),
            UiEvent::Focus(focus) => {
                self.end_resize(out);
                self.window_focus = focus;
                self.panes.sync_focus(self.model.focused, focus, out);
                out.push(Action::Redraw);
            }
        }
    }

    /// The IME's composition goes to the overlay's or the rename's input, else the terminal.
    fn preedit(&mut self, text: &str, out: &mut Vec<Action>) {
        match self.ime_input() {
            Some(input) => input.set_preedit(text, None),
            None => {
                if let Some(view) = self.focused_view() {
                    view.set_preedit(text);
                }
            }
        }
        out.push(Action::Redraw);
    }

    /// The IME's text goes where its composition went.
    fn commit(&mut self, text: &str, out: &mut Vec<Action>) {
        match self.ime_input() {
            Some(input) => input.commit(text),
            None => out.extend(self.focused_view().and_then(|view| view.commit(text))),
        }
        out.push(Action::Redraw);
    }

    fn search_text_width(&self) -> u32 {
        self.text.width(strings::SEARCH_OR_RUN, TextSize::Small)
    }

    fn pointer_moved(&mut self, point: Point, out: &mut Vec<Action>) {
        self.pointer = Some(point);
        if self.overlay_hover(point, out) || self.sidebar_dragged(point, out) {
            self.hover_divider(None, out); // the overlay or the drag has the pointer
            return;
        }
        self.hover_divider(Some(point), out);
        if self.captured_motion(point, out) {
            return;
        }
        let edge = layout::resize_edge(&self.spec, point)
            .or_else(|| {
                layout::on_sidebar_grip(&self.layout, &self.spec, point).then_some(ResizeEdge::East)
            })
            .or_else(|| self.divider_edge(point));
        if let Some(edge) = edge {
            out.push(Action::SetCursor(CursorIcon::Resize(edge)));
            return;
        }
        let layout = self.layout;
        let title =
            self.titlebar.hit(layout.titlebar, self.spec.scale, self.search_text_width(), point);
        let row = self.sidebar.hit(&self.model, layout.sidebar, self.row_height(), point);
        let hovered = self.sidebar.hovered() != row;
        if self.titlebar.hover(title, out) | self.sidebar.hover(row, out) {
            out.push(Action::Redraw);
        }
        if hovered {
            self.hover_tooltip(row, out);
        }
        self.hover_empty(point, out);
        if point.is_in(layout.terminal) {
            out.push(Action::SetCursor(CursorIcon::Text));
            if let Some(session) = self.pane_at(point) {
                self.pane_mouse(session, MouseAction::Motion(None), point, out);
                self.terminal_hover(session, point, out);
                return;
            }
        }
        self.unhover_others(None);
    }

    /// Motion while a button is held on the terminal, a divider or the sidebar's edge; `false`
    /// when nothing captured the pointer.
    fn captured_motion(&mut self, point: Point, out: &mut Vec<Action>) -> bool {
        match self.capture {
            Some(Capture::Terminal(session)) => self.terminal_drag(session, point, out),
            Some(Capture::Divider(index)) => self.drag_divider(index, point, out),
            Some(Capture::SidebarGrip) => self.drag_sidebar(point.x, out),
            Some(Capture::Titlebar | Capture::Sidebar) | None => return false,
        }
        true
    }

    fn pressed(&mut self, click: Click, out: &mut Vec<Action>) {
        self.clear_refusal(out);
        self.clear_notice(out);
        self.pointer_took_over(out);
        let point = click.point;
        if self.pressed_over(click, out) {
            return;
        }
        if click.button == PointerButton::Left && self.edge_pressed(point, out) {
            return;
        }
        let layout = self.layout;
        if let Some(hit) =
            self.titlebar.hit(layout.titlebar, self.spec.scale, self.search_text_width(), point)
        {
            self.capture = Some(Capture::Titlebar);
            self.titlebar.press(hit, click, self.settings.double_click, out);
            return;
        }
        if click.button == PointerButton::Left && self.empty_press(point, out) {
            return;
        }
        if let Some(row) = self.sidebar.hit(&self.model, layout.sidebar, self.row_height(), point) {
            self.sidebar_pressed(row, click, out);
            return;
        }
        if let Some(session) = self.pane_at(point) {
            self.capture = Some(Capture::Terminal(session));
            self.focus_pane(session, out);
            self.terminal_press(session, click, out);
        }
    }

    /// A left press on a window edge, the status bar's restart offer, the sidebar's edge or a
    /// divider; `false` elsewhere.
    fn edge_pressed(&mut self, point: Point, out: &mut Vec<Action>) -> bool {
        if let Some(edge) = layout::resize_edge(&self.spec, point) {
            out.push(Action::ResizeWindow(edge));
        } else if self.model.refused.is_some() && point.is_in(self.layout.status) {
            out.push(Action::Command(Command::RestartDaemon));
        } else if layout::on_sidebar_grip(&self.layout, &self.spec, point) {
            self.capture = Some(Capture::SidebarGrip);
        } else {
            return self.divider_pressed(point);
        }
        true
    }

    fn released(&mut self, click: Click, out: &mut Vec<Action>) {
        self.overlay_release(out);
        match self.capture.take() {
            Some(Capture::Terminal(session)) => self.terminal_release(session, click, out),
            Some(Capture::Divider(index)) => {
                self.divider_released(index, click, out);
                self.hover_divider(Some(click.point), out);
            }
            Some(Capture::Titlebar) => {
                let width = self.search_text_width();
                let hit =
                    self.titlebar.hit(self.layout.titlebar, self.spec.scale, width, click.point);
                self.titlebar.release(hit, out);
                out.push(Action::Redraw);
            }
            Some(Capture::Sidebar) => self.sidebar_released(click, out),
            Some(Capture::SidebarGrip) => {
                out.push(Action::SidebarResized(self.settings.sidebar_width));
            }
            None => {}
        }
    }

    pub(super) fn row_height(&self) -> u32 {
        row_height(self.settings.density, &self.settings.chrome, self.spec.scale)
    }

    /// The sidebar's edge was dragged to physical `x`: 160–420 px (`docs/09` §1).
    fn drag_sidebar(&mut self, x: u32, out: &mut Vec<Action>) {
        let width = layout::sidebar_width_at(&self.layout, &self.spec, x);
        if self.spec.sidebar != SidebarMode::Expanded(width) {
            self.settings.sidebar_width = width;
            self.spec.sidebar = SidebarMode::Expanded(width);
            self.relayout();
            out.push(Action::Redraw);
        }
    }

    fn wheel(&mut self, delta: WheelDelta, out: &mut Vec<Action>) {
        if let Some(point) = self.pointer {
            // A notch scrolls a dialog by one row; pixels are taken as they come.
            #[allow(
                clippy::cast_possible_truncation,
                reason = "`as` saturates; a wheel turn is small"
            )]
            let pixels = match delta {
                WheelDelta::Lines(notches) => {
                    (-f64::from(notches) * f64::from(self.row_height())) as i32
                }
                WheelDelta::Pixels(pixels) => (-pixels) as i32,
            };
            if self.overlay_wheel(pixels, point, out) {
                return;
            }
        }
        let Some(point) = self.pointer else { return };
        let Some(session) = self.pane_at(point) else { return };
        let speed = f64::from(self.settings.scroll_speed);
        let lines = match delta {
            WheelDelta::Lines(notches) => f64::from(notches) * speed,
            WheelDelta::Pixels(pixels) => {
                self.wheel_pixels += pixels;
                let height = self.terminal_metrics.map_or(1, |(metrics, ..)| metrics.height.max(1));
                let lines = (self.wheel_pixels / f64::from(height)).trunc();
                self.wheel_pixels -= lines * f64::from(height);
                lines
            }
        };
        // `as` saturates; a wheel never turns billions of lines.
        #[allow(clippy::cast_possible_truncation, reason = "saturating")]
        let lines = lines.round() as i32;
        if lines != 0
            && let Some(view) = self.panes.view_mut(session)
        {
            view.wheel(lines, point, self.modifiers, out);
            out.push(Action::Redraw);
        }
    }

    fn key(&mut self, event: &KeyEvent<'_>, out: &mut Vec<Action>) {
        self.pane_input(event.state, out);
        if event.state == crate::input::KeyState::Pressed {
            self.clear_notice(out);
        }
        if self.overlay_key(event, out) || self.rename_key(event, out) {
            return;
        }
        if self.pass_through == PassThrough::Off && self.smart_key(event, out) {
            return;
        }
        let command = self.keymap.lookup(event);
        if self.pass_through == PassThrough::On && command != Some(Command::PassThrough) {
            self.terminal_key(event, out);
            return;
        }
        match command {
            Some(command) if self.sidebar_command(command, out) => {}
            Some(command) if self.pane_command(command, out) => {}
            Some(Command::PassThrough) => {
                self.pass_through = match self.pass_through {
                    PassThrough::On => PassThrough::Off,
                    PassThrough::Off => PassThrough::On,
                };
            }
            Some(Command::ScrollPageUp) => self.page(ScrollDirection::Up, out),
            Some(Command::ScrollPageDown) => self.page(ScrollDirection::Down, out),
            Some(Command::WindowMenu) => {
                // At the pointer, else at the titlebar's origin (keyboard: `docs/09` §1.1).
                let origin = Point::new(self.layout.titlebar.x, self.layout.titlebar.bottom());
                out.push(Action::WindowMenu(self.pointer.unwrap_or(origin)));
            }
            Some(Command::MinimizeWindow) => out.push(Action::Minimize),
            Some(Command::MaximizeWindow) => out.push(Action::ToggleMaximize),
            Some(Command::CloseWindow) => out.push(Action::CloseWindow),
            Some(Command::FocusChrome) => self.focus_chrome(),
            Some(Command::ToggleSidebar) => self.toggle_sidebar(),
            Some(Command::ZoomPane) => self.zoom_pane(out),
            Some(Command::Copy) => {
                let _copied = self.copy(ferrum_proto::ClipboardTarget::Clipboard, out);
            }
            Some(Command::Paste) => self.paste_board(ferrum_proto::ClipboardTarget::Clipboard, out),
            Some(command) => out.push(Action::Command(command)),
            None => {
                self.unbound_key(event, out);
                return;
            }
        }
        out.push(Action::Redraw);
    }
}

impl WindowView {
    /// Collapses the sidebar to the rail or expands it (`docs/09` §1).
    fn toggle_sidebar(&mut self) {
        self.spec.sidebar = match self.spec.sidebar {
            SidebarMode::Rail => SidebarMode::Expanded(self.settings.sidebar_width),
            SidebarMode::Expanded(_) => SidebarMode::Rail,
        };
        self.relayout();
    }

    /// A key for the focused pane's program.
    pub(super) fn terminal_key(&mut self, event: &KeyEvent<'_>, out: &mut Vec<Action>) {
        if let Some(view) = self.focused_view() {
            view.key(event, out);
        }
    }

    fn page(&mut self, direction: ScrollDirection, out: &mut Vec<Action>) {
        if let Some(view) = self.focused_view() {
            view.page(direction, out);
        }
    }
}
