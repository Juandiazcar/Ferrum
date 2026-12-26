//! Whether the window manager lets Ferrum draw its windows' frames (`FR-UI-012`, `docs/11` §4.1).
//! On X11 a client-drawn titlebar needs a window manager that moves and resizes a window when the
//! window asks (`_NET_WM_MOVERESIZE`), and a tiling one has its own ways: with those, the
//! platform's titlebar is used. Wayland compositors, macOS and Windows take part as they are.
//!
//! The server is asked on a thread of its own, for it may be slow or silent ([`ask`]).

use std::io;
use std::sync::mpsc::channel;
use std::time::Duration;

use raw_window_handle::RawDisplayHandle;

#[cfg(any(target_os = "linux", all(test, target_os = "macos")))]
mod x11;

/// How long the server has to answer. One on this machine needs about a millisecond, and the first
/// window waits for it.
const DEADLINE: Duration = Duration::from_millis(500);
/// The stack of the threads that ask and wait (`docs/03` §3 rule 9).
const STACK: usize = 256 * 1_024;

/// Whether `display` has a window manager to [`ask`]: only X11 does.
pub fn can_ask(display: RawDisplayHandle) -> bool {
    cfg!(target_os = "linux")
        && matches!(display, RawDisplayHandle::Xlib(_) | RawDisplayHandle::Xcb(_))
}

/// Asks the X server of `$DISPLAY` and tells `answer`, on another thread, whether windows should
/// have the platform's frame although a client-drawn one is wanted. When the server cannot be
/// asked or is silent, they should: any window manager can move such a window.
///
/// # Errors
/// The OS error of starting a thread; `answer` is not called then.
pub fn ask(answer: impl FnOnce(bool) + Send + 'static) -> io::Result<()> {
    ask_within(DEADLINE, query, answer)
}

fn ask_within(
    deadline: Duration,
    query: impl FnOnce() -> bool + Send + 'static,
    answer: impl FnOnce(bool) + Send + 'static,
) -> io::Result<()> {
    let thread = |name: &str| std::thread::Builder::new().name(name.into()).stack_size(STACK);
    let (tell, told) = channel();
    let _asking = thread("x11-ask").spawn(move || {
        let _late = tell.send(query()); // after the deadline nobody waits for it
    })?;
    let _waiting = thread("x11-wait").spawn(move || {
        answer(told.recv_timeout(deadline).unwrap_or_else(|_| {
            tracing::warn!("the X server did not answer; windows get the native titlebar");
            true
        }));
    })?;
    Ok(())
}

#[cfg(target_os = "linux")]
fn query() -> bool {
    x11::connect().and_then(|(server, screen)| x11::manager(&server, screen)).map_or_else(
        |error| {
            tracing::warn!(%error, "the window manager could not be asked");
            true
        },
        |manager| wants_native_frames(manager.as_ref()),
    )
}

#[cfg(not(target_os = "linux"))]
fn query() -> bool {
    false // nobody asks: see `can_ask`
}

/// What a window manager of X11 says of itself (EWMH); what it does not say is empty.
#[cfg_attr(not(target_os = "linux"), allow(dead_code, reason = "only X11 has one to ask"))]
#[derive(Debug, Default)]
struct Manager {
    /// `_NET_WM_NAME` of its window.
    name: Vec<u8>,
    /// Whether `_NET_SUPPORTED` has `_NET_WM_MOVERESIZE`.
    has_move_resize: bool,
}

/// Tiling window managers, by how the names they give themselves begin. Those that do not know
/// `_NET_WM_MOVERESIZE` need no name here.
#[cfg_attr(not(target_os = "linux"), allow(dead_code, reason = "see `Manager`"))]
const TILING: [&str; 11] = [
    "awesome",
    "bspwm",
    "dwm",
    "herbstluftwm",
    "hyprland", // "Hyprland :D", for a program of XWayland
    "i3",
    "leftwm",
    "qtile",
    "spectrwm",
    "wlroots wm", // sway and its kin, for a program of XWayland
    "xmonad",
];

/// The rule: without a window manager a native frame would be no frame.
#[cfg_attr(not(target_os = "linux"), allow(dead_code, reason = "see `Manager`"))]
fn wants_native_frames(manager: Option<&Manager>) -> bool {
    let is_tiling = |manager: &Manager| {
        TILING.iter().any(|name| {
            let start = manager.name.get(..name.len());
            start.is_some_and(|start| start.eq_ignore_ascii_case(name.as_bytes()))
        })
    };
    manager.is_some_and(|manager| !manager.has_move_resize || is_tiling(manager))
}

#[cfg(test)]
mod tests;
