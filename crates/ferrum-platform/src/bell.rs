//! The system's alert sound, for `terminal.bell = "audible"` (`FR-TERM-018`): the sound and its
//! volume are the user's, set in the system.
//!
//! - macOS: `NSBeep` (`AppKit`, looked up in the loaded images, not linked: `ferrumd` uses this
//!   crate too).
//! - Windows: `MessageBeep`.
//! - Linux X11: `XBell` on the window's own display connection. Wayland has no bell every
//!   compositor offers: the visual bell alone tells there.

use raw_window_handle::RawDisplayHandle;

/// Plays the alert sound; it returns at once. Call it on the thread of the window, `display`
/// being the window's. `false` where the system has none to ask for.
pub fn ring(display: RawDisplayHandle) -> bool {
    imp::ring(display)
}

#[cfg(target_os = "macos")]
#[allow(unsafe_code, reason = "docs/05 §4: one AppKit call with SAFETY")]
mod imp {
    use raw_window_handle::RawDisplayHandle;

    pub(super) fn ring(_: RawDisplayHandle) -> bool {
        let Some(beep) = crate::pointer::symbol(c"NSBeep") else { return false };
        // SAFETY: the address is that of AppKit's `void NSBeep(void)`.
        let beep =
            unsafe { std::mem::transmute::<*mut std::ffi::c_void, unsafe extern "C" fn()>(beep) };
        // SAFETY: no argument; it only asks the system to play the user's alert sound.
        unsafe { beep() };
        true
    }
}

#[cfg(windows)]
#[allow(unsafe_code, reason = "docs/05 §4: one Win32 call with SAFETY")]
mod imp {
    use raw_window_handle::RawDisplayHandle;
    use windows_sys::Win32::System::Diagnostics::Debug::MessageBeep;
    use windows_sys::Win32::UI::WindowsAndMessaging::MB_OK;

    pub(super) fn ring(_: RawDisplayHandle) -> bool {
        // SAFETY: takes a constant and queues the default beep; no pointer is passed.
        unsafe { MessageBeep(MB_OK) != 0 }
    }
}

#[cfg(all(unix, not(target_os = "macos")))]
#[allow(unsafe_code, reason = "docs/05 §4: two Xlib calls with SAFETY")]
mod imp {
    use raw_window_handle::RawDisplayHandle;
    use x11_dl::xlib::{Display, Xlib};

    pub(super) fn ring(display: RawDisplayHandle) -> bool {
        let RawDisplayHandle::Xlib(display) = display else { return false };
        let (Some(display), Ok(xlib)) = (display.display, Xlib::open()) else { return false };
        let display = display.as_ptr().cast::<Display>();
        // SAFETY: `display` is the live Xlib connection `winit` owns for the window, used on its
        // thread; volume 0 is the user's own; both calls only write to the connection.
        unsafe {
            (xlib.XBell)(display, 0);
            (xlib.XFlush)(display);
        }
        true
    }
}
