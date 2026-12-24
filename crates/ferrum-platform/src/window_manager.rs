//! Whether the window manager lets Ferrum draw its windows' frames (`FR-UI-012`, `docs/11` §4.1).
//! On X11 a client-drawn titlebar needs a window manager that moves and resizes a window when the
//! window asks (`_NET_WM_MOVERESIZE`), and a tiling one has its own ways: with those, the
//! platform's titlebar is used. Wayland compositors, macOS and Windows take part as they are.

use raw_window_handle::RawDisplayHandle;

/// Whether windows on `display` should have the platform's frame although a client-drawn one is
/// asked for. On X11 it asks the server, over a connection of its own: call it once.
pub fn wants_native_frames(display: RawDisplayHandle) -> bool {
    imp::manager(display).is_some_and(|manager| manager.wants_native_frames())
}

/// What a window manager of X11 says of itself (EWMH).
#[cfg_attr(not(target_os = "linux"), allow(dead_code, reason = "only X11 has one to ask"))]
#[derive(Debug, Default)]
struct Manager {
    /// `_NET_WM_NAME` of its window.
    name: String,
    /// Whether `_NET_SUPPORTED` has `_NET_WM_MOVERESIZE`.
    has_move_resize: bool,
}

/// Tiling window managers, by the name they give themselves. Those that do not know
/// `_NET_WM_MOVERESIZE` need no name here.
const TILING: [&str; 10] = [
    "awesome",
    "bspwm",
    "dwm",
    "herbstluftwm",
    "i3",
    "leftwm",
    "qtile",
    "spectrwm",
    "wlroots wm", // sway and its kin, for a program of XWayland
    "xmonad",
];

impl Manager {
    #[cfg_attr(not(target_os = "linux"), allow(dead_code, reason = "see `Manager`"))]
    fn wants_native_frames(&self) -> bool {
        !self.has_move_resize || TILING.iter().any(|name| self.name.eq_ignore_ascii_case(name))
    }
}

#[cfg(target_os = "linux")]
mod imp {
    use raw_window_handle::RawDisplayHandle;
    use x11rb::connection::Connection as _;
    use x11rb::protocol::xproto::{Atom, AtomEnum, ConnectionExt as _, GetPropertyReply, Window};
    use x11rb::rust_connection::RustConnection;

    use super::Manager;

    /// Most 4-byte units read of a property: `_NET_SUPPORTED` has about a hundred.
    const MAX_UNITS: u32 = 1_024;

    /// The window manager; `None` without one (a bare server, where a native frame would be no
    /// frame) or when the server does not answer.
    pub(super) fn manager(display: RawDisplayHandle) -> Option<Manager> {
        if !matches!(display, RawDisplayHandle::Xlib(_) | RawDisplayHandle::Xcb(_)) {
            return None;
        }
        let (server, screen) = RustConnection::connect(None).ok()?;
        let root = server.setup().roots.get(screen)?.root;
        let check = atom(&server, b"_NET_SUPPORTING_WM_CHECK")?;
        let window = property(&server, root, (check, AtomEnum::WINDOW.into()))?;
        let window = window.value32()?.next()?;
        let name = (atom(&server, b"_NET_WM_NAME")?, atom(&server, b"UTF8_STRING")?);
        let name = property(&server, window, name).map(|reply| reply.value).unwrap_or_default();
        let move_resize = atom(&server, b"_NET_WM_MOVERESIZE")?;
        let supported = (atom(&server, b"_NET_SUPPORTED")?, AtomEnum::ATOM.into());
        let supported = property(&server, root, supported)?;
        let has_move_resize = supported.value32()?.any(|atom| atom == move_resize);
        Some(Manager { name: String::from_utf8_lossy(&name).into_owned(), has_move_resize })
    }

    fn atom(server: &RustConnection, name: &[u8]) -> Option<Atom> {
        Some(server.intern_atom(false, name).ok()?.reply().ok()?.atom)
    }

    /// The property `name` of the type `kind`; `None` when `window` has none or is gone.
    fn property(
        server: &RustConnection,
        window: Window,
        (name, kind): (Atom, Atom),
    ) -> Option<GetPropertyReply> {
        let asked = server.get_property(false, window, name, kind, 0, MAX_UNITS).ok()?;
        asked.reply().ok().filter(|reply| reply.type_ == kind)
    }
}

#[cfg(not(target_os = "linux"))]
mod imp {
    use raw_window_handle::RawDisplayHandle;

    pub(super) fn manager(_: RawDisplayHandle) -> Option<super::Manager> {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tiling_managers_and_those_that_cannot_move_a_window_get_native_frames() {
        let wants = |name: &str, has_move_resize| {
            Manager { name: name.into(), has_move_resize }.wants_native_frames()
        };
        for desktop in ["GNOME Shell", "KWin", "Xfwm4", "Openbox", "Mutter (Muffin)", ""] {
            assert!(!wants(desktop, true), "{desktop}");
            assert!(wants(desktop, false), "{desktop} without _NET_WM_MOVERESIZE");
        }
        for tiling in ["i3", "awesome", "LeftWM", "wlroots wm"] {
            assert!(wants(tiling, true), "{tiling}");
        }
    }

    #[test]
    fn a_display_that_is_not_x11_keeps_the_frame_asked_for() {
        let displays = [
            RawDisplayHandle::Windows(raw_window_handle::WindowsDisplayHandle::new()),
            RawDisplayHandle::AppKit(raw_window_handle::AppKitDisplayHandle::new()),
        ];
        for display in displays {
            assert!(!wants_native_frames(display));
        }
    }
}
