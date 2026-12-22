//! One window's UI (`docs/09` §1): the layout, the titlebar, sidebar, terminal panes and status
//! bar, their events and their painting. `ferrum-app` feeds it [`UiEvent`]s, interprets the
//! [`Action`]s it returns and gives it the window buffer to paint.
//!
//! Painting is damage-limited (`docs/02` §6): each chrome region repaints only when its look
//! differs from what the buffer holds ([`RegionHistory`], by the buffer's age), and each
//! terminal pane repaints only changed rows; [`WindowView::paint`] returns the union of
//! rectangles for `present_with_damage`.

mod clipboard;
mod events;
mod focus;
mod keys;
mod overlays;
mod paint;
mod pane_divider;
mod pane_drop;
mod pane_events;
mod pane_input;
mod pane_paint;
mod pane_state;
mod search;
mod settings;
mod sidebar_events;
mod terminal_mouse;
mod typing;

use std::time::Duration;

use ferrum_config::{Settings, SidebarState};
use ferrum_proto::{DaemonMessage, ProtoError, SessionId};
use ferrum_render::font::{CellMetrics, FontSpec};
use ferrum_render::{Glyphs, Rect};

use crate::action::{Action, Wake};
use crate::draw::{Tiles, UiText};
use crate::error::UiError;
use crate::geometry::{Point, Scale};
use crate::input::{KittyKeyboard, Modifiers};
use crate::keymap::Keymap;
use crate::layout::{LayoutSpec, Platform, SidebarMode, TitlebarStyle, WindowLayout, WindowState};
use crate::model::Model;
use crate::overlay::Overlay;
use crate::panes::Panes;
use crate::terminal::{BoldIsBright, Resolver, TerminalView, WindowFocus};
use crate::theme::Theme;
use crate::tokens;
use crate::widgets::RegionHistory;
use crate::widgets::empty::CardState;
use crate::widgets::sidebar::Sidebar;
use crate::widgets::status_bar::StatusBar;
use crate::widgets::titlebar::Titlebar;
use crate::widgets::tooltip::Tooltip;

pub use clipboard::{ClipboardExtras, Notice};
pub use events::{ButtonState, UiEvent, WheelDelta};
pub use focus::FocusStop;
use settings::WindowSettings;

/// Whether every key goes to the terminal (`docs/09` §7 pass-through toggle).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
enum PassThrough {
    On,
    Off,
}

/// Where a pressed button was pressed, so its motion and release go there.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Capture {
    /// The pane of this session.
    Terminal(SessionId),
    /// Dragging divider `usize` (pre-order split index).
    Divider(usize),
    Titlebar,
    Sidebar,
    /// Dragging the sidebar's edge.
    SidebarGrip,
}

/// One window's widgets and state.
#[derive(Debug)]
pub struct WindowView {
    settings: WindowSettings,
    theme: Theme,
    spec: LayoutSpec,
    layout: WindowLayout,
    titlebar: Titlebar,
    sidebar: Sidebar,
    status: StatusBar,
    panes: Panes,
    /// Whether the window has the keyboard focus (`FR-TERM-017`).
    window_focus: WindowFocus,
    /// Pane gestures under way (`pane_events.rs`).
    pane_state: pane_state::PaneState,
    model: Model,
    keymap: Keymap,
    modifiers: Modifiers,
    pointer: Option<Point>,
    capture: Option<Capture>,
    wheel_pixels: f64,
    pass_through: PassThrough,
    regions: [RegionHistory; paint::REGIONS],
    /// Where the keyboard is in the chrome; `None`: the terminal has it (`docs/09` §10).
    focus: Option<FocusStop>,
    text: UiText,
    tiles: Tiles,
    damage: Vec<Rect>,
    terminal_metrics: Option<(CellMetrics, u64, u32)>,
    platform: Platform,
    layers: Layers,
    /// What the daemon can do with projects (its protocol minor): the menu disables the rest.
    protocol: crate::overlay::Protocol,
    /// The platform's clipboard extras (`docs/11` §5).
    extras: ClipboardExtras,
    /// A key the window took, while it is held: its repeats and release are the window's too.
    held_key: Option<crate::input::Key>,
    /// The status bar's notice, until the next key or click.
    notice: Option<String>,
    /// Where the pressed button's events go on a terminal pane.
    pressed_for: terminal_mouse::PressedFor,
    /// Whether an auto-scroll step is asked for.
    auto_scroll: terminal_mouse::AutoScroll,
    /// Find in scrollback.
    search: search::Search,
    /// The protocol minor of the daemon.
    minor: u16,
}

/// What the window draws over its regions, and its state.
#[derive(Debug, Default)]
struct Layers {
    /// The menu, picker, dialog or quick switch open.
    overlay: Option<Overlay>,
    /// The session tooltip shown, and where.
    tooltip: Option<(Tooltip, Rect)>,
    /// The session item the pointer rests on, waiting for the tooltip delay.
    tooltip_pending: Option<SessionId>,
    /// The empty state's buttons under the pointer, held and with the keyboard.
    empty: CardState,
    /// Something drawn over other regions went away: the next frame repaints everything.
    repaint_all: bool,
    /// What is drawn over the panes, by the age of the buffer: where it was, they repaint.
    over_panes: RegionHistory,
}

/// Which way the window is drawn.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WindowStyle {
    /// Platform family.
    pub platform: Platform,
    /// Titlebar style (`window.titlebar` setting or `--native-titlebar`).
    pub titlebar: TitlebarStyle,
}

impl WindowView {
    /// A window drawn in `style`, sized by the first [`UiEvent::Resized`].
    pub fn new(style: WindowStyle, settings: &Settings, theme: Theme, keymap: Keymap) -> Self {
        let window_settings = WindowSettings::of(settings);
        let sidebar = match settings.window.sidebar {
            SidebarState::Collapsed => SidebarMode::Rail,
            _ => SidebarMode::Expanded(window_settings.sidebar_width),
        };
        let bold =
            if settings.appearance.bold_is_bright { BoldIsBright::On } else { BoldIsBright::Off };
        let resolver = Resolver::new(theme.terminal.clone(), bold)
            .with_dim(settings.appearance.dim_text.get());
        let spec = LayoutSpec {
            size: (0, 0),
            scale: Scale::ONE,
            platform: style.platform,
            titlebar: style.titlebar,
            sidebar,
            state: WindowState::Normal,
            status_height: u32::from(window_settings.chrome.status_bar_height.get()),
            sidebar_grip: u32::from(window_settings.chrome.sidebar_grip.get()),
        };
        let button_height = u32::from(window_settings.chrome.button_height.get());
        Self {
            theme,
            spec,
            layout: WindowLayout::compute(&spec),
            titlebar: Titlebar::new(style.platform, button_height),
            sidebar: Sidebar::default(),
            status: StatusBar::default(),
            panes: Panes::new(resolver, kitty_of(settings))
                .with_chrome(window_settings.chrome)
                .with_links(settings.terminal.link_characters.clone()),
            window_focus: WindowFocus::Focused,
            pane_state: pane_state::PaneState::default(),
            model: Model::default(),
            keymap,
            modifiers: Modifiers::NONE,
            pointer: None,
            capture: None,
            wheel_pixels: 0.0,
            pass_through: PassThrough::Off,
            regions: [RegionHistory::default(); paint::REGIONS],
            focus: None,
            text: UiText::default(),
            tiles: Tiles::default(),
            damage: Vec::new(),
            terminal_metrics: None,
            platform: style.platform,
            layers: Layers::default(),
            protocol: crate::overlay::Protocol::default(),
            extras: ClipboardExtras::current(),
            held_key: None,
            notice: None,
            pressed_for: terminal_mouse::PressedFor::default(),
            auto_scroll: terminal_mouse::AutoScroll::default(),
            settings: window_settings,
            search: search::Search::default(),
            minor: 0,
        }
    }

    /// Uses `width` (logical pixels, clamped to 160–420) for the expanded sidebar: the width the
    /// user last dragged it to (`window.toml`).
    pub fn set_sidebar_width(&mut self, width: u32) {
        let width = width.clamp(tokens::SIDEBAR_MIN, tokens::SIDEBAR_MAX);
        self.settings.sidebar_width = width;
        if let SidebarMode::Expanded(_) = self.spec.sidebar {
            self.spec.sidebar = SidebarMode::Expanded(width);
            self.relayout();
        }
    }

    /// How often the cursor blinks while it does (`appearance.cursor_blink_ms`); `None` when it
    /// does not, so no timer runs (`NFR-PERF-06`: blink only when focused and enabled).
    pub fn cursor_blink(&self) -> Option<Duration> {
        let blinks = self.terminal().is_some_and(TerminalView::cursor_blinks);
        blinks.then_some(self.settings.cursor_blink)
    }

    /// The blink timer fired: flips the focused pane's cursor; `true` when a frame is needed.
    pub fn blink(&mut self) -> bool {
        self.focused_view().is_some_and(TerminalView::blink)
    }

    /// The terminal font size in logical pixels (13 pt = 13 px, Q-36).
    pub fn font_size(&self) -> f32 {
        self.settings.font.size_px
    }

    /// Sets the terminal font size (font bigger / smaller / reset); call
    /// [`prepare`](Self::prepare) after.
    pub fn set_font_size(&mut self, size_px: f32) {
        self.settings.font.size_px = size_px;
        self.terminal_metrics = None;
    }

    /// The pointer's last position in the window.
    pub fn pointer(&self) -> Option<Point> {
        self.pointer
    }

    /// The layout.
    pub fn layout(&self) -> WindowLayout {
        self.layout
    }

    /// The model shown.
    pub fn model(&self) -> &Model {
        &self.model
    }

    /// Replaces the model; `true` when it changed (repaint). A new layout or focused session
    /// changes the panes: the ones that went are detached and the new ones attached by the next
    /// [`prepare`](Self::prepare).
    pub fn set_model(&mut self, model: Model) -> bool {
        let changed = self.model != model;
        if (&model.layout, model.focused) != (&self.model.layout, self.model.focused) {
            self.panes.show(model.layout.as_ref(), model.focused);
            // The keyboard went to another pane (Ctrl+Tab, Go to session, a sidebar click): a
            // zoom on another pane ends, so the focused pane is the one shown (`docs/09` §1).
            if self.panes.zoomed().is_some_and(|zoomed| Some(zoomed) != model.focused) {
                self.panes.end_zoom();
            }
        }
        self.model = model;
        if changed {
            self.close_orphan_dialog();
            self.layout_overlay();
        }
        changed
    }

    /// The focused pane's terminal view (session attached, grid size), if a pane is focused.
    pub fn terminal(&self) -> Option<&TerminalView> {
        self.panes.view(self.model.focused?)
    }

    /// The terminal view of `session`'s pane, if one shows it.
    pub fn pane_view(&self, session: SessionId) -> Option<&TerminalView> {
        self.panes.view(session)
    }

    fn focused_view(&mut self) -> Option<&mut TerminalView> {
        self.panes.view_mut(self.model.focused?)
    }

    /// Where the input method should place its window: the search query, else the focused pane's
    /// cursor cell.
    pub fn ime_area(&self) -> Option<Rect> {
        self.query_area().or_else(|| self.terminal()?.ime_area())
    }

    /// Sets the protocol minor version negotiated with the daemon (its `Welcome`): below
    /// [`ferrum_proto::HISTORY_WINDOW_MINOR`] the history does not scroll (see
    /// [`TerminalView::set_protocol_minor`]).
    pub fn set_protocol_minor(&mut self, minor: u16) {
        self.panes.set_protocol_minor(minor);
        self.minor = minor;
        self.protocol = if minor >= ferrum_proto::PROJECTS_MINOR {
            crate::overlay::Protocol::Projects
        } else {
            crate::overlay::Protocol::Older
        };
    }

    /// Applies a daemon message to the pane of its session; `true` when a frame is needed.
    /// A pane that must be attached again, or a history to ask for again, pushes its action.
    ///
    /// # Errors
    /// [`ProtoError`] for a malformed row.
    pub fn apply(
        &mut self,
        message: &DaemonMessage,
        out: &mut Vec<Action>,
    ) -> Result<bool, ProtoError> {
        if self.matches_found(message, out) {
            return Ok(true);
        }
        let changed = self.panes.apply(message, out)?;
        if let Some(session) = crate::panes::session_with_new_text(message) {
            self.text_changed(session, out);
        }
        Ok(changed)
    }

    /// A timer of [`Action::Wake`] fired.
    pub fn wake(&mut self, wake: Wake, out: &mut Vec<Action>) {
        match wake {
            Wake::Search => self.refresh_search(out),
        }
    }

    /// Recomputes the metrics and the panes' layout for the glyphs' fonts; pushes the session
    /// resizes the new grids need, the attachments of new panes, the detachments of panes that
    /// went and the focus reports. Call after a resize, a scale change, a font change or a new
    /// model, and before painting.
    ///
    /// # Errors
    /// [`UiError::Font`] when the fonts cannot draw at the size.
    pub fn prepare(&mut self, glyphs: &Glyphs, out: &mut Vec<Action>) -> Result<(), UiError> {
        let text = self.text.key();
        self.text.update(glyphs, self.spec.scale)?;
        if self.text.key() != text {
            self.layout_overlay(); // the chrome's text widths changed
        }
        let hidpi = self.spec.scale.get() * 100.0 / f32::from(self.settings.ui_scale.max(1));
        let key = (glyphs.generation(), hidpi.to_bits());
        let metrics = match self.terminal_metrics {
            Some((metrics, generation, scale)) if (generation, scale) == key => metrics,
            _ => {
                let spec = FontSpec { scale_factor: hidpi, ..self.settings.font };
                let metrics = glyphs.fonts().cell_metrics(&spec)?;
                self.terminal_metrics = Some((metrics, key.0, key.1));
                metrics
            }
        };
        let cell = self.cell_layout(metrics);
        let sizes = self.pane_sizes(cell);
        self.pane_state.laid_out = Some((sizes, cell));
        if self.panes.lay_out(self.layout.terminal, sizes, cell, out) {
            self.layers.repaint_all = true; // panes moved: every row is somewhere else
        }
        self.panes.sync_focus(self.model.focused, self.window_focus, out);
        self.sync_search(out);
        Ok(())
    }

    fn relayout(&mut self) {
        self.layout = WindowLayout::compute(&self.spec);
        self.regions.iter_mut().for_each(RegionHistory::clear);
        self.layout_overlay();
    }
}

fn kitty_of(settings: &Settings) -> KittyKeyboard {
    if settings.terminal.kitty_keyboard { KittyKeyboard::Enabled } else { KittyKeyboard::Disabled }
}

#[cfg(test)]
mod clipboard_tests;
#[cfg(test)]
mod keyboard_tests;
#[cfg(test)]
mod pane_flow_tests;
#[cfg(test)]
mod pane_tests;
#[cfg(test)]
mod pane_zoom_tests;
#[cfg(test)]
mod search_tests;
#[cfg(test)]
mod sidebar_tests;
#[cfg(test)]
mod tests;
