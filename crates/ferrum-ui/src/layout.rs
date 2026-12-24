//! The window layout engine (`docs/09` §1): titlebar on top, status bar at the bottom, the
//! sidebar on the left and the terminal area in the rest, inside the 1 px border, plus the resize
//! hit areas of a client-drawn window (`docs/09` §1.1). Pure: rectangles in, rectangles out, so it is tested
//! without a window (`docs/08` §2, UI logic).

pub mod panes;

use ferrum_render::Rect;

use crate::geometry::{Point, Scale, split_bottom, split_left, split_top};
use crate::tokens;

/// The platform family whose conventions differ (`docs/11` §5: app shortcuts, decorations).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Platform {
    /// macOS: Cmd shortcuts, native traffic lights in a 38 px titlebar.
    Mac,
    /// Linux and Windows: Ctrl+Shift shortcuts, Ferrum's own window controls.
    Other,
}

impl Platform {
    /// The platform this program was built for.
    pub const fn current() -> Self {
        if cfg!(target_os = "macos") { Self::Mac } else { Self::Other }
    }
}

/// Who draws the titlebar (`FR-UI-012`, `docs/09` §1.1).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum TitlebarStyle {
    /// Ferrum draws it (with window controls except on macOS).
    Custom,
    /// The platform draws it: no titlebar row in the layout.
    Native,
}

/// The sidebar's state (`docs/09` §1).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SidebarMode {
    /// Full sidebar of this width in logical pixels.
    Expanded(u32),
    /// The icon rail.
    Rail,
}

/// Whether the window is maximized or fullscreen: no resize edges then.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum WindowState {
    /// A normal window.
    Normal,
    /// Maximized.
    Maximized,
    /// Fullscreen: as maximized, and macOS hides the traffic lights (`docs/11` §4.1).
    Fullscreen,
}

/// What the layout depends on.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LayoutSpec {
    /// Window size in physical pixels.
    pub size: (u32, u32),
    /// Physical pixels per logical pixel (`HiDPI` × UI scale).
    pub scale: Scale,
    /// Platform family.
    pub platform: Platform,
    /// Titlebar style.
    pub titlebar: TitlebarStyle,
    /// Sidebar state.
    pub sidebar: SidebarMode,
    /// Window state.
    pub state: WindowState,
    /// Status bar height in logical pixels (`appearance.chrome.status_bar_height`).
    pub status_height: u32,
    /// Width of the sidebar's resize grip in logical pixels (`appearance.chrome.sidebar_grip`).
    pub sidebar_grip: u32,
}

/// The regions of a window, in physical pixels.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct WindowLayout {
    /// Whole window.
    pub window: Rect,
    /// The client-drawn titlebar (empty with the native titlebar).
    pub titlebar: Rect,
    /// The sidebar (or the rail).
    pub sidebar: Rect,
    /// The terminal area (the active project's panes).
    pub terminal: Rect,
    /// The status bar.
    pub status: Rect,
}

impl WindowLayout {
    /// Lays out a window.
    pub fn compute(spec: &LayoutSpec) -> Self {
        let scale = spec.scale;
        let window = Rect::new(0, 0, spec.size.0, spec.size.1);
        let border = window_border(spec);
        let content = crate::geometry::inset(window, border, border);
        let titlebar_height = match (spec.titlebar, spec.platform) {
            (TitlebarStyle::Native, _) => 0,
            (TitlebarStyle::Custom, Platform::Mac) => tokens::TITLEBAR_HEIGHT_MAC,
            (TitlebarStyle::Custom, Platform::Other) => tokens::TITLEBAR_HEIGHT,
        };
        let (titlebar, rest) = split_top(content, scale.px(titlebar_height));
        let (status, rest) = split_bottom(rest, scale.px(spec.status_height));
        let sidebar_width = match spec.sidebar {
            SidebarMode::Expanded(width) => width,
            SidebarMode::Rail => tokens::SIDEBAR_RAIL,
        };
        let (sidebar, terminal) = split_left(rest, scale.px(sidebar_width));
        Self { window, titlebar, sidebar, terminal, status }
    }
}

/// Whether Ferrum draws the window's frame: a custom titlebar on Linux and Windows (macOS keeps
/// its native frame, `docs/11` §4.1).
fn is_client_drawn(spec: &LayoutSpec) -> bool {
    spec.titlebar == TitlebarStyle::Custom && spec.platform == Platform::Other
}

/// The width in physical pixels of the window's border (`docs/09` §1.1: 1 px in the theme's
/// border color) for a client-drawn, normal window; 0 otherwise (maximized windows have no
/// border, the platform frames native ones).
pub fn window_border(spec: &LayoutSpec) -> u32 {
    if is_client_drawn(spec) && spec.state == WindowState::Normal {
        spec.scale.line(tokens::WINDOW_BORDER)
    } else {
        0
    }
}

/// A window edge or corner under the pointer, for a client-side resize.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ResizeEdge {
    /// Top edge.
    North,
    /// Bottom edge.
    South,
    /// Right edge.
    East,
    /// Left edge.
    West,
    /// Top-right corner.
    NorthEast,
    /// Top-left corner.
    NorthWest,
    /// Bottom-right corner.
    SouthEast,
    /// Bottom-left corner.
    SouthWest,
}

/// The resize area under `point` (`docs/09` §1.1: 6 px edge and corner hit areas), only for a
/// client-drawn, normal window on Linux and Windows: maximized windows and native titlebars do not
/// resize from Ferrum's pixels, and on macOS the window keeps its native frame, which the system
/// resizes (`docs/11` §4.1: transparent titlebar, native traffic lights).
pub fn resize_edge(spec: &LayoutSpec, point: Point) -> Option<ResizeEdge> {
    if !is_client_drawn(spec) || spec.state != WindowState::Normal {
        return None;
    }
    let edge = spec.scale.line(tokens::RESIZE_EDGE);
    let (width, height) = spec.size;
    let west = point.x < edge;
    let east = point.x >= width.saturating_sub(edge);
    let north = point.y < edge;
    let south = point.y >= height.saturating_sub(edge);
    match (north, south, west, east) {
        (true, _, true, _) => Some(ResizeEdge::NorthWest),
        (true, _, _, true) => Some(ResizeEdge::NorthEast),
        (_, true, true, _) => Some(ResizeEdge::SouthWest),
        (_, true, _, true) => Some(ResizeEdge::SouthEast),
        (true, ..) => Some(ResizeEdge::North),
        (_, true, ..) => Some(ResizeEdge::South),
        (.., true, _) => Some(ResizeEdge::West),
        (.., true) => Some(ResizeEdge::East),
        _ => None,
    }
}

/// Whether `point` is on the expanded sidebar's resize grip (`docs/09` §1: resizable 160–420 px),
/// a band of `appearance.chrome.sidebar_grip` centered on its right edge.
pub fn on_sidebar_grip(layout: &WindowLayout, spec: &LayoutSpec, point: Point) -> bool {
    if !matches!(spec.sidebar, SidebarMode::Expanded(_)) {
        return false;
    }
    let grip = spec.scale.line(spec.sidebar_grip);
    let edge = layout.sidebar.right();
    let band =
        Rect::new(edge.saturating_sub(grip / 2), layout.sidebar.y, grip, layout.sidebar.height);
    point.is_in(band)
}

/// The sidebar width in logical pixels for a pointer at physical `x`, clamped to 160–420 px
/// (`docs/09` §1).
pub fn sidebar_width_at(layout: &WindowLayout, spec: &LayoutSpec, x: u32) -> u32 {
    let physical = x.saturating_sub(layout.sidebar.x);
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss, reason = "saturating")]
    let logical = (f64::from(physical) / f64::from(spec.scale.get())).round() as u32;
    logical.clamp(tokens::SIDEBAR_MIN, tokens::SIDEBAR_MAX)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn spec(platform: Platform, titlebar: TitlebarStyle) -> LayoutSpec {
        LayoutSpec {
            size: (1440, 900),
            scale: Scale::ONE,
            platform,
            titlebar,
            sidebar: SidebarMode::Expanded(248),
            state: WindowState::Normal,
            status_height: 24,
            sidebar_grip: 4,
        }
    }

    #[test]
    fn the_reference_window_is_split_as_docs_09_draws_it() {
        let layout = WindowLayout::compute(&spec(Platform::Other, TitlebarStyle::Custom));
        // Inside the 1 px border of a client-drawn window.
        assert_eq!(layout.titlebar, Rect::new(1, 1, 1438, 36));
        assert_eq!(layout.status, Rect::new(1, 875, 1438, 24));
        assert_eq!(layout.sidebar, Rect::new(1, 37, 248, 838));
        assert_eq!(layout.terminal, Rect::new(249, 37, 1190, 838));
        let mac = WindowLayout::compute(&spec(Platform::Mac, TitlebarStyle::Custom));
        assert_eq!(mac.titlebar, Rect::new(0, 0, 1440, 38), "the native frame");
        let native = WindowLayout::compute(&spec(Platform::Other, TitlebarStyle::Native));
        assert_eq!(native.titlebar.height, 0);
        assert_eq!(native.sidebar.y, 0);
        for state in [WindowState::Maximized, WindowState::Fullscreen] {
            let whole = LayoutSpec { state, ..spec(Platform::Other, TitlebarStyle::Custom) };
            assert_eq!(WindowLayout::compute(&whole).titlebar, Rect::new(0, 0, 1440, 36));
        }
    }

    #[test]
    fn hidpi_and_the_rail_scale_every_region() {
        let mut spec = spec(Platform::Other, TitlebarStyle::Custom);
        spec.size = (2880, 1800);
        spec.scale = Scale::new(2.0).unwrap();
        spec.sidebar = SidebarMode::Rail;
        let layout = WindowLayout::compute(&spec);
        assert_eq!(layout.titlebar.height, 72);
        assert_eq!(layout.sidebar.width, 96);
        assert_eq!(layout.terminal.width, 2880 - 96 - 4, "a 2 px border on each side");
    }

    #[test]
    fn tiny_windows_do_not_overflow() {
        let mut spec = spec(Platform::Other, TitlebarStyle::Custom);
        spec.size = (1, 1);
        let layout = WindowLayout::compute(&spec);
        assert_eq!(layout.terminal.width, 0);
        assert_eq!(layout.terminal.height, 0);
        spec.size = (10_000, 10_000);
        spec.scale = Scale::new(1e9).unwrap();
        assert_eq!(WindowLayout::compute(&spec).terminal.height, 0);
    }

    #[test]
    fn resize_edges_cover_six_pixels_and_corners_win() {
        let spec = spec(Platform::Other, TitlebarStyle::Custom);
        let at = |x, y| resize_edge(&spec, Point::new(x, y));
        assert_eq!(at(0, 0), Some(ResizeEdge::NorthWest));
        assert_eq!(at(1439, 899), Some(ResizeEdge::SouthEast));
        assert_eq!(at(5, 400), Some(ResizeEdge::West));
        assert_eq!(at(6, 400), None);
        assert_eq!(at(700, 894), Some(ResizeEdge::South));
        assert_eq!(at(1434, 0), Some(ResizeEdge::NorthEast));
        for state in [WindowState::Maximized, WindowState::Fullscreen] {
            assert_eq!(resize_edge(&LayoutSpec { state, ..spec }, Point::new(0, 0)), None);
        }
        let native = LayoutSpec { titlebar: TitlebarStyle::Native, ..spec };
        assert_eq!(resize_edge(&native, Point::new(0, 0)), None);
        let mac = LayoutSpec { platform: Platform::Mac, ..spec };
        assert_eq!(resize_edge(&mac, Point::new(0, 0)), None, "macOS resizes its native frame");
    }

    #[test]
    fn the_sidebar_grip_and_width_bounds() {
        let spec = spec(Platform::Other, TitlebarStyle::Custom);
        let layout = WindowLayout::compute(&spec);
        assert!(on_sidebar_grip(&layout, &spec, Point::new(249, 300)));
        assert!(on_sidebar_grip(&layout, &spec, Point::new(247, 300)));
        assert!(!on_sidebar_grip(&layout, &spec, Point::new(240, 300)));
        let wide = LayoutSpec { sidebar_grip: 16, ..spec };
        assert!(on_sidebar_grip(&layout, &wide, Point::new(241, 300)), "the grip setting");
        assert_eq!(sidebar_width_at(&layout, &spec, 10), 160);
        assert_eq!(sidebar_width_at(&layout, &spec, 301), 300);
        assert_eq!(sidebar_width_at(&layout, &spec, 5_000), 420);
        let rail = LayoutSpec { sidebar: SidebarMode::Rail, ..spec };
        assert!(!on_sidebar_grip(&WindowLayout::compute(&rail), &rail, Point::new(48, 300)));
    }
}
