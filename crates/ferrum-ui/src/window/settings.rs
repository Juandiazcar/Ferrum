//! The settings a window reads, taken from [`Settings`] when it is made and when they change.

use std::time::Duration;

use ferrum_config::{
    Chrome, Keybindings, MaxRecipeSessions, MaxRoots, MaxSessions, ProjectLimits, Settings,
    SidebarState, StatusBar as StatusSettings,
};
use ferrum_proto::SETTINGS_MINOR;
use ferrum_render::font::FontSpec;

use super::{WindowStyle, WindowView};
use crate::geometry::Scale;
use crate::input::KittyKeyboard;
use crate::keymap::Keymap;
use crate::layout::{LayoutSpec, SidebarMode, WindowState};
use crate::panes::Panes;
use crate::terminal::{BoldIsBright, Resolver};
use crate::theme::{Theme, blend};
use crate::widgets::sidebar::RowDensity;

/// The settings the window reads, taken from [`Settings`].
#[derive(Debug, Clone, PartialEq)]
pub(super) struct WindowSettings {
    pub(super) sidebar_width: u32,
    pub(super) chrome: Chrome,
    /// Whether the panes' background takes the project's color (`appearance.project_tint`).
    pub(super) is_tinted: bool,
    pub(super) density: RowDensity,
    pub(super) padding: (u32, u32),
    pub(super) ui_scale: u16,
    pub(super) status: StatusSettings,
    pub(super) double_click: Duration,
    pub(super) cursor_blink: Duration,
    pub(super) scroll_speed: u16,
    pub(super) font: FontSpec,
    pub(super) tooltip_delay: Duration,
    /// Drag threshold in logical pixels.
    pub(super) drag_threshold: u32,
    /// Longest project or session name (`projects.limits.max_name_chars`).
    pub(super) name_chars: usize,
    /// What a project may have (`projects.limits`).
    pub(super) limits: ProjectLimits,
    /// Cells a keyboard resize moves a divider (`window.pane_resize_cells`).
    pub(super) pane_resize_cells: u32,
    /// Whether transitions move (`appearance.animations` on, `reduced_motion` off).
    pub(super) motion: Motion,
    /// How long the refused-split shake lasts (`appearance.chrome.shake_ms`).
    pub(super) shake: Duration,
    /// How deep a pane's edge zones are for a dragged session, in percent
    /// (`window.drop_edge_percent`).
    pub(super) drop_edge_percent: u8,
    /// The terminal section (copy, paste, OSC 52 and link settings, WP-11).
    pub(super) terminal: ferrum_config::Terminal,
    /// The pace of auto-scroll while a selection is dragged (`terminal.auto_scroll_ms`).
    pub(super) auto_scroll: Duration,
}

/// The layout of a window drawn in `style` before it has a size.
pub(super) fn first_layout(
    style: WindowStyle,
    settings: &Settings,
    window: &WindowSettings,
) -> LayoutSpec {
    let sidebar = match settings.window.sidebar {
        SidebarState::Collapsed => SidebarMode::Rail,
        _ => SidebarMode::Expanded(window.sidebar_width),
    };
    LayoutSpec {
        size: (0, 0),
        scale: Scale::ONE,
        platform: style.platform,
        titlebar: style.titlebar,
        sidebar,
        state: WindowState::Normal,
        status_height: u32::from(window.chrome.status_bar_height.get()),
        sidebar_grip: u32::from(window.chrome.sidebar_grip.get()),
    }
}

/// The panes, empty, as `settings` want their terminals.
pub(super) fn panes_of(theme: &Theme, settings: &Settings, chrome: Chrome) -> Panes {
    Panes::new(resolver_of(settings, theme), kitty_of(settings))
        .with_chrome(chrome)
        .with_images(settings)
        .with_links(settings.terminal.link_characters.clone())
}

/// Whether transitions run (`docs/09` §10: "optional"; §11 reduced motion).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Motion {
    /// They run.
    Full,
    /// They do not (animations off or reduced motion): no timed effect at all; a refused split
    /// shows a static mark instead of the shake.
    Still,
}

impl WindowSettings {
    pub(super) fn of(settings: &Settings, theme: &Theme) -> Self {
        let appearance = &settings.appearance;
        Self {
            sidebar_width: u32::from(appearance.sidebar_width.get()),
            chrome: appearance.chrome,
            is_tinted: appearance.project_tint,
            density: match appearance.sidebar_density {
                ferrum_config::Density::Compact => RowDensity::Compact,
                _ => RowDensity::Comfortable,
            },
            padding: (u32::from(appearance.padding_x.get()), u32::from(appearance.padding_y.get())),
            ui_scale: appearance.ui_scale.get(),
            status: settings.window.status_bar,
            double_click: Duration::from_millis(u64::from(settings.window.double_click_ms.get())),
            cursor_blink: Duration::from_millis(u64::from(appearance.cursor_blink_ms.get())),
            scroll_speed: settings.terminal.scroll_speed.get(),
            tooltip_delay: Duration::from_millis(u64::from(settings.window.tooltip_delay_ms.get())),
            drag_threshold: u32::from(settings.window.drag_threshold.get()),
            name_chars: usize::from(settings.projects.limits.max_name_chars.get()),
            limits: settings.projects.limits,
            pane_resize_cells: u32::from(settings.window.pane_resize_cells.get()),
            motion: if appearance.animations && !appearance.reduced_motion {
                Motion::Full
            } else {
                Motion::Still
            },
            shake: Duration::from_millis(u64::from(appearance.chrome.shake_ms.get())),
            drop_edge_percent: settings.window.drop_edge_percent.get(),
            terminal: settings.terminal.clone(),
            auto_scroll: Duration::from_millis(u64::from(settings.terminal.auto_scroll_ms.get())),
            font: FontSpec {
                size_px: theme.fonts.size(appearance).get(),
                scale_factor: 1.0,
                line_height: appearance.line_height.get(),
                letter_spacing_px: appearance.letter_spacing.get(),
            },
        }
    }
}

/// What the window takes with changed settings.
#[derive(Debug, Clone, Copy)]
pub struct SettingsChange<'a> {
    /// The settings so far.
    pub before: &'a Settings,
    /// The settings now.
    pub after: &'a Settings,
    /// The shortcuts now.
    pub bindings: &'a Keybindings,
}

impl WindowView {
    /// Follows changed settings, shortcuts and `theme` at once (`docs/09` §8 "changes apply
    /// live"); call [`prepare`](Self::prepare) after. What the user changed in the window for
    /// this run (the sidebar's width and state, the font size) stays unless its own setting
    /// changed.
    pub fn apply_settings(&mut self, change: SettingsChange<'_>, theme: Theme) {
        let SettingsChange { before, after, bindings } = change;
        let (old, new) = (&before.appearance, &after.appearance);
        let mut settings = WindowSettings::of(after, &theme);
        if old.sidebar_width == new.sidebar_width {
            settings.sidebar_width = self.settings.sidebar_width;
        }
        if self.theme.fonts.size(old) == theme.fonts.size(new) {
            settings.font.size_px = self.settings.font.size_px;
        }
        let is_rail = if before.window.sidebar == after.window.sidebar {
            self.spec.sidebar == SidebarMode::Rail
        } else {
            after.window.sidebar == SidebarState::Collapsed
        };
        self.spec.sidebar =
            if is_rail { SidebarMode::Rail } else { SidebarMode::Expanded(settings.sidebar_width) };
        self.spec.status_height = u32::from(settings.chrome.status_bar_height.get());
        self.spec.sidebar_grip = u32::from(settings.chrome.sidebar_grip.get());
        self.titlebar.set_button_height(u32::from(settings.chrome.button_height.get()));
        self.panes.apply_settings(after, resolver_of(after, &theme), kitty_of(after));
        self.keymap = Keymap::new(self.platform, bindings);
        (self.settings, self.theme) = (settings, theme);
        self.terminal_metrics = None;
        self.tint_panes();
        self.layers.repaint_all = true;
        if let Some(panel) = self.layers.settings_panel() {
            panel.set_theme_fonts(&self.theme.fonts);
            panel.refresh(after, bindings);
        }
        self.relayout();
    }
}

impl WindowView {
    /// Gives the panes the background of the theme, with a little of the color of the project
    /// shown when `appearance.project_tint` is on (`docs/09` §5).
    pub(super) fn tint_panes(&mut self) {
        let background = self.theme.terminal.background;
        let project = self.model.shown_project().filter(|_| self.settings.is_tinted);
        let percent = self.settings.chrome.project_tint.get();
        self.panes.set_background(
            project.map_or(background, |project| blend(project.color, background, percent)),
        );
    }

    /// `windows` windows of the app hold images within the one limit of the settings.
    pub fn share_images(&mut self, windows: usize, out: &mut Vec<crate::Action>) {
        self.panes.share_images(windows, out);
    }

    /// Bytes of that limit the window takes, the pixels to come included; 0: it shows no images.
    pub fn image_bytes(&self) -> usize {
        self.panes.image_bytes()
    }

    /// Takes what the user has open and changed for this run in `old`, the window this one
    /// replaces: the font size, the sidebar, the pass-through mode, the notice and the search.
    pub fn take_over(&mut self, old: &mut Self, out: &mut Vec<crate::Action>) {
        self.settings.sidebar_width = old.settings.sidebar_width;
        self.spec.sidebar = old.spec.sidebar;
        self.pass_through = old.pass_through;
        self.notice = old.notice.take().or(self.notice.take());
        self.layers.overlay = old.layers.overlay.take();
        self.layers.covered = std::mem::take(&mut old.layers.covered);
        self.set_home(std::mem::take(&mut old.home));
        self.set_font_size(old.font_size());
        self.relayout();
        self.take_search(old, out);
    }
}

/// How the panes resolve the colors of `theme`.
pub(super) fn resolver_of(settings: &Settings, theme: &Theme) -> Resolver {
    let appearance = &settings.appearance;
    let bold = if appearance.bold_is_bright { BoldIsBright::On } else { BoldIsBright::Off };
    Resolver::new(theme.terminal.clone(), bold)
        .with_dim(appearance.dim_text.get())
        .with_min_contrast(appearance.minimum_contrast.get())
}

pub(super) fn kitty_of(settings: &Settings) -> KittyKeyboard {
    if settings.terminal.kitty_keyboard { KittyKeyboard::Enabled } else { KittyKeyboard::Disabled }
}

/// The limits a daemon of protocol 1.`minor` holds projects to, `limits` being those of the
/// settings: one before 1.7 keeps the settings it started with, so only the bounds are sure.
pub fn known_limits(mut limits: ProjectLimits, minor: u16) -> ProjectLimits {
    if minor < SETTINGS_MINOR {
        limits.max_roots = MaxRoots::new(MaxRoots::MAX).unwrap_or_default();
        limits.max_sessions = MaxSessions::new(MaxSessions::MAX).unwrap_or_default();
        limits.max_recipe_sessions =
            MaxRecipeSessions::new(MaxRecipeSessions::MAX).unwrap_or_default();
    }
    limits
}
