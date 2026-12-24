//! The UI's window style, resize edges and cursors as `winit`'s.

use ferrum_ui::layout::{Platform, ResizeEdge, TitlebarStyle};
use ferrum_ui::{CursorIcon, WindowStyle};
use winit::window::{CursorIcon as WinitCursor, ResizeDirection, Window, WindowAttributes};

/// The app name in the platform's window list.
const TITLE: &str = "Ferrum";

pub(super) fn attributes(style: WindowStyle) -> WindowAttributes {
    let attributes = platform(Window::default_attributes().with_title(TITLE));
    match (style.titlebar, style.platform) {
        (TitlebarStyle::Native, _) => attributes,
        (TitlebarStyle::Custom, Platform::Mac) => mac_titlebar(attributes),
        (TitlebarStyle::Custom, Platform::Other) => attributes.with_decorations(false),
    }
}

/// The name by which a Linux desktop finds Ferrum's `.desktop` file, its icon and its other
/// windows: the Wayland app id and the X11 `WM_CLASS` (`winit` keeps one for both).
#[cfg(target_os = "linux")]
fn platform(attributes: WindowAttributes) -> WindowAttributes {
    use winit::platform::wayland::WindowAttributesExtWayland as _;
    attributes.with_name("ferrum", "ferrum")
}

/// The system's own shadow, which a window without decorations has only when it asks
/// (`docs/09` §1.1).
#[cfg(windows)]
fn platform(attributes: WindowAttributes) -> WindowAttributes {
    use winit::platform::windows::WindowAttributesExtWindows as _;
    attributes.with_undecorated_shadow(true)
}

#[cfg(not(any(target_os = "linux", windows)))]
fn platform(attributes: WindowAttributes) -> WindowAttributes {
    attributes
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

pub(super) fn direction(edge: ResizeEdge) -> ResizeDirection {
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

pub(super) fn cursor(icon: CursorIcon) -> WinitCursor {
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
