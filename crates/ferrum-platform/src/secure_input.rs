//! Secure event input of macOS (`docs/11` §3, *Secure Keyboard Entry*): while a process holds it,
//! other apps cannot observe the keystrokes. The system counts the calls of each process and
//! lets go of what a process held when it ends, also in a crash.

use std::marker::PhantomData;

use crate::pointer::symbol;

type Call = unsafe extern "C" fn() -> i32;

/// The hold of this process, let go when it is dropped. It stays on the thread that made it, the
/// main one, as the calls ask.
#[derive(Debug, Default)]
pub struct SecureInput {
    is_held: bool,
    main_thread: PhantomData<*const ()>,
}

impl SecureInput {
    /// Holds it; `false` when the system refused.
    pub fn hold(&mut self) -> bool {
        if !self.is_held {
            self.is_held = call(symbol(c"EnableSecureEventInput"));
        }
        self.is_held
    }

    /// Lets go of it.
    pub fn release(&mut self) {
        if self.is_held {
            self.is_held = !call(symbol(c"DisableSecureEventInput"));
        }
    }

    /// Whether this process holds it.
    pub fn is_held(&self) -> bool {
        self.is_held
    }
}

impl Drop for SecureInput {
    fn drop(&mut self) {
        self.release();
    }
}

/// Calls one of the two functions; `true` when it succeeded. They are looked up, not linked, as
/// `symbol` explains: the UI has them through `AppKit`.
#[allow(unsafe_code, reason = "docs/05 §4: two Carbon calls with SAFETY")]
fn call(function: Option<*mut std::ffi::c_void>) -> bool {
    let Some(function) = function else { return false };
    // SAFETY: the address is that of `EnableSecureEventInput` or `DisableSecureEventInput`, both
    // `OSStatus (void)` (`CarbonEventsCore.h`), `OSStatus` being an `SInt32`.
    let function = unsafe { std::mem::transmute::<*mut std::ffi::c_void, Call>(function) };
    // SAFETY: they take nothing, and `SecureInput` calls them in pairs on one thread.
    let status = unsafe { function() };
    if status != 0 {
        tracing::warn!(status, "secure keyboard entry could not be changed");
    }
    status == 0
}

#[cfg(test)]
#[allow(unsafe_code, reason = "test code: asks the system")]
mod tests {
    use super::*;

    #[link(name = "Carbon", kind = "framework")]
    unsafe extern "C" {
        fn IsSecureEventInputEnabled() -> u8;
    }

    fn is_on() -> bool {
        // SAFETY: it takes nothing and returns a `Boolean`.
        unsafe { IsSecureEventInputEnabled() != 0 }
    }

    #[test]
    fn the_system_holds_it_until_it_is_released_or_dropped() {
        let before = is_on(); // another app may hold it
        let mut input = SecureInput::default();
        assert!(!input.is_held(), "off by default");
        assert!(input.hold() && input.hold());
        assert!(is_on());
        input.release();
        assert!(!input.is_held());
        assert_eq!(is_on(), before, "held twice, released once");
        assert!(input.hold());
        drop(input);
        assert_eq!(is_on(), before);
    }
}
