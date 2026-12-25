//! Where the mouse pointer is on the desktop, asked when files are dropped on a window: the
//! windowing library reports a drop without its position (`docs/14` Q-46), and the sidebar takes
//! only drops over itself (`FR-PROJ-002`).
//!
//! - macOS: `CGEventGetLocation` of a new event (Core Graphics, looked up in the loaded images,
//!   not linked), in points of the global display space (origin at the top left of the main
//!   display).
//! - Windows: `GetCursorPos`, in physical pixels (the UI is per-monitor DPI aware).
//! - Linux X11: `XQueryPointer` on the window's own display connection ([`pointer_in_window`],
//!   `docs/14` Q-46 option A), in physical pixels of the window; Xlib is the library `winit`
//!   already loaded, opened through `x11-dl`. Wayland gives a client no pointer position outside
//!   its events (and `winit` delivers no drop there, `docs/11` §5).

/// The unit of a [`PointerPosition`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PointerUnit {
    /// Logical points (macOS): multiply by the window's scale factor for physical pixels.
    Points,
    /// Physical pixels (Windows).
    Pixels,
}

/// The pointer's position on the desktop.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PointerPosition {
    /// Horizontal, from the left.
    pub x: f64,
    /// Vertical, from the top.
    pub y: f64,
    /// The unit.
    pub unit: PointerUnit,
}

/// The pointer's position on the desktop, when the platform tells it (macOS, Windows).
pub fn pointer_position() -> Option<PointerPosition> {
    imp::position()
}

/// The pointer's place in `window` in physical pixels, asked of the X server (X11 only;
/// `None` elsewhere, see [`pointer_position`]).
pub fn pointer_in_window(
    display: raw_window_handle::RawDisplayHandle,
    window: raw_window_handle::RawWindowHandle,
) -> Option<(i32, i32)> {
    x11::in_window(display, window)
}

#[cfg(all(unix, not(target_os = "macos")))]
#[allow(unsafe_code, reason = "docs/05 §4: one Xlib call with SAFETY")]
mod x11 {
    use raw_window_handle::{RawDisplayHandle, RawWindowHandle};
    use x11_dl::xlib::{Display, Xlib};

    pub(super) fn in_window(
        display: RawDisplayHandle,
        window: RawWindowHandle,
    ) -> Option<(i32, i32)> {
        let (RawDisplayHandle::Xlib(display), RawWindowHandle::Xlib(window)) = (display, window)
        else {
            return None; // Wayland, or an XCB window `winit` does not create
        };
        let display = display.display?.as_ptr().cast::<Display>();
        let xlib = Xlib::open().ok()?;
        let (mut root, mut child, mut mask) = (0, 0, 0);
        let (mut root_x, mut root_y, mut x, mut y) = (0, 0, 0, 0);
        // SAFETY: `display` is the live Xlib connection `winit` owns for this window (the handle
        // is borrowed from the window during the call), `window.window` is its X window id, and
        // every out pointer is a valid local of the type Xlib writes.
        let same_screen = unsafe {
            (xlib.XQueryPointer)(
                display,
                window.window,
                &raw mut root,
                &raw mut child,
                &raw mut root_x,
                &raw mut root_y,
                &raw mut x,
                &raw mut y,
                &raw mut mask,
            )
        };
        (same_screen != 0).then_some((x, y))
    }
}

#[cfg(not(all(unix, not(target_os = "macos"))))]
mod x11 {
    use raw_window_handle::{RawDisplayHandle, RawWindowHandle};

    pub(super) fn in_window(_: RawDisplayHandle, _: RawWindowHandle) -> Option<(i32, i32)> {
        None
    }
}

#[cfg(target_os = "macos")]
#[allow(unsafe_code, reason = "docs/05 §4: Core Graphics FFI, each call with SAFETY")]
mod imp {
    use std::ffi::{CStr, c_char, c_void};

    use super::{PointerPosition, PointerUnit};

    #[repr(C)]
    #[derive(Clone, Copy)]
    struct CGPoint {
        x: f64,
        y: f64,
    }

    type Create = unsafe extern "C" fn(*const c_void) -> *mut c_void;
    type Location = unsafe extern "C" fn(*const c_void) -> CGPoint;
    type Release = unsafe extern "C" fn(*const c_void);

    /// `dlsym`'s handle that searches every image already loaded (`<dlfcn.h>`).
    const RTLD_DEFAULT: *mut c_void = -2_isize as *mut c_void;

    unsafe extern "C" {
        fn dlsym(handle: *mut c_void, symbol: *const c_char) -> *mut c_void;
    }

    /// The address of `name` among the loaded images. Core Graphics is looked up, not linked:
    /// linking it would load it into every process using this crate, `ferrumd` included
    /// (+0.5 MB `phys_footprint`); the UI has it loaded through `AppKit`.
    pub(crate) fn symbol(name: &CStr) -> Option<*mut c_void> {
        // SAFETY: `name` is a valid C string and RTLD_DEFAULT a documented handle.
        let address = unsafe { dlsym(RTLD_DEFAULT, name.as_ptr()) };
        (!address.is_null()).then_some(address)
    }

    pub(super) fn position() -> Option<PointerPosition> {
        let create = symbol(c"CGEventCreate")?;
        let location = symbol(c"CGEventGetLocation")?;
        let release = symbol(c"CFRelease")?;
        // SAFETY: the addresses are those of the Core Graphics/Foundation functions with these
        // exact C signatures (`CGEventRef CGEventCreate(CGEventSourceRef)`, `CGPoint
        // CGEventGetLocation(CGEventRef)`, `void CFRelease(CFTypeRef)`).
        let (create, location, release) = unsafe {
            (
                std::mem::transmute::<*mut c_void, Create>(create),
                std::mem::transmute::<*mut c_void, Location>(location),
                std::mem::transmute::<*mut c_void, Release>(release),
            )
        };
        // SAFETY: a null source is allowed and gives an event with the current pointer location;
        // the result is checked for null.
        let event = unsafe { create(std::ptr::null()) };
        if event.is_null() {
            return None;
        }
        // SAFETY: `event` is a valid CGEvent created above.
        let point = unsafe { location(event) };
        // SAFETY: `event` was created by this function (a "Create" call) and is released once.
        unsafe { release(event) };
        Some(PointerPosition { x: point.x, y: point.y, unit: PointerUnit::Points })
    }
}

#[cfg(target_os = "macos")]
pub(crate) use imp::symbol;

#[cfg(windows)]
#[allow(unsafe_code, reason = "docs/05 §4: one Win32 call with SAFETY")]
mod imp {
    use windows_sys::Win32::Foundation::POINT;
    use windows_sys::Win32::UI::WindowsAndMessaging::GetCursorPos;

    use super::{PointerPosition, PointerUnit};

    pub(super) fn position() -> Option<PointerPosition> {
        let mut point = POINT { x: 0, y: 0 };
        // SAFETY: `point` is a valid, writable POINT for the call.
        if unsafe { GetCursorPos(&raw mut point) } == 0 {
            return None;
        }
        let unit = PointerUnit::Pixels;
        Some(PointerPosition { x: f64::from(point.x), y: f64::from(point.y), unit })
    }
}

#[cfg(not(any(target_os = "macos", windows)))]
mod imp {
    use super::PointerPosition;

    pub(super) fn position() -> Option<PointerPosition> {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_position_is_known_where_the_platform_tells_it() {
        let position = pointer_position();
        if cfg!(windows) {
            let position = position.expect("Windows reports the pointer");
            assert!(position.x.is_finite() && position.y.is_finite());
        } else if cfg!(target_os = "macos") {
            // Core Graphics is loaded only where something loaded it (the UI's AppKit).
            assert!(position.is_none_or(|p| p.x.is_finite() && p.y.is_finite()));
        } else {
            assert!(position.is_none());
        }
    }

    /// The real `XQueryPointer`: a window placed at a known offset of the root sees the pointer that
    /// much further up and to the left. Skipped without `DISPLAY` (CI sets it with `xvfb-run`); with
    /// it, a server that does not answer is a failure, so the test is never skipped unseen.
    #[cfg(all(unix, not(target_os = "macos")))]
    #[test]
    #[allow(unsafe_code, reason = "test: opens an X display and a window of its own")]
    fn the_pointer_is_found_in_a_window_on_x11() {
        use std::ptr::NonNull;

        use raw_window_handle::{XlibDisplayHandle, XlibWindowHandle};
        use x11_dl::xlib::Xlib;

        const PLACE: (i32, i32) = (7, 11);
        if std::env::var_os("DISPLAY").is_none_or(|display| display.is_empty()) {
            return;
        }
        let xlib = Xlib::open().expect("libX11");
        // SAFETY: a null name opens the display of `DISPLAY`; the result is checked for null.
        let display = unsafe { (xlib.XOpenDisplay)(std::ptr::null()) };
        let handle = NonNull::new(display).expect("the X server of DISPLAY");
        // SAFETY: `display` is open until `XCloseDisplay` below, on this thread only; the window
        // is a child of its root, never mapped, and goes with the connection.
        let (root, window) = unsafe {
            let root = (xlib.XDefaultRootWindow)(display);
            let (x, y) = PLACE;
            (root, (xlib.XCreateSimpleWindow)(display, root, x, y, 50, 50, 0, 0, 0))
        };
        let pointer = |window| {
            let display = XlibDisplayHandle::new(Some(handle.cast()), 0);
            pointer_in_window(display.into(), XlibWindowHandle::new(window).into())
        };
        // The user may be moving the mouse: compare two readings of the root around the window's.
        let found = (0..100).find_map(|_| {
            let (before, inside, after) = (pointer(root)?, pointer(window)?, pointer(root)?);
            (before == after).then_some((before, inside))
        });
        // SAFETY: opened above and not used after this.
        unsafe { (xlib.XCloseDisplay)(display) };
        let (on_root, inside) = found.expect("the server tells the pointer's place");
        assert_eq!(inside, (on_root.0 - PLACE.0, on_root.1 - PLACE.1));
    }

    /// With Core Graphics loaded (as `AppKit` loads it in the UI), the pointer is found.
    #[cfg(target_os = "macos")]
    #[test]
    #[allow(unsafe_code, reason = "test: loads a system framework")]
    fn the_position_is_found_once_core_graphics_is_loaded() {
        unsafe extern "C" {
            fn dlopen(path: *const std::ffi::c_char, mode: i32) -> *mut std::ffi::c_void;
        }
        let path = c"/System/Library/Frameworks/CoreGraphics.framework/CoreGraphics";
        // SAFETY: a valid C string path; RTLD_LAZY (1).
        let handle = unsafe { dlopen(path.as_ptr(), 1) };
        assert!(!handle.is_null());
        let position = pointer_position().expect("found once loaded");
        assert!(position.x.is_finite() && position.y.is_finite());
    }
}
