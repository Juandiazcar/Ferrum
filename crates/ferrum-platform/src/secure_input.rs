//! Secure event input of macOS (`docs/11` §3, *Secure Keyboard Entry*): while a process holds it,
//! other apps cannot observe the keystrokes. The system counts the calls of each process and
//! lets go of what a process held when it ends, also in a crash.

use crate::pointer::symbol;

type Call = unsafe extern "C" fn() -> i32;

/// The two calls of the system, each `true` when it succeeded; a test has its own, for whether
/// the system's is on depends on every process.
pub trait SecureEventInput: std::fmt::Debug {
    /// One more hold of this process.
    fn enable(&mut self) -> bool;
    /// One less.
    fn disable(&mut self) -> bool;
}

/// Those of Carbon. They are looked up, not linked, as `symbol` explains: the UI has them through
/// `AppKit`.
#[derive(Debug)]
struct Carbon;

impl SecureEventInput for Carbon {
    fn enable(&mut self) -> bool {
        call(symbol(c"EnableSecureEventInput"))
    }

    fn disable(&mut self) -> bool {
        call(symbol(c"DisableSecureEventInput"))
    }
}

/// The hold of this process, let go when it is dropped. It stays on the thread that made it, the
/// main one, as the calls ask.
#[derive(Debug)]
pub struct SecureInput {
    is_held: bool,
    system: Box<dyn SecureEventInput>,
}

impl Default for SecureInput {
    fn default() -> Self {
        Self::with(Box::new(Carbon))
    }
}

impl SecureInput {
    /// Not held yet, by the calls of `system`.
    pub fn with(system: Box<dyn SecureEventInput>) -> Self {
        Self { is_held: false, system }
    }

    /// Holds it; `false` when the system refused.
    pub fn hold(&mut self) -> bool {
        if !self.is_held {
            self.is_held = self.system.enable();
        }
        self.is_held
    }

    /// Lets go of it.
    pub fn release(&mut self) {
        if self.is_held {
            self.is_held = !self.system.disable();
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
#[allow(unsafe_code, reason = "test code: links the framework that has the calls")]
mod tests {
    use std::cell::Cell;
    use std::rc::Rc;

    use super::*;

    /// The holds of the process, as the system counts them; `None` when it refuses.
    #[derive(Debug, Default, Clone)]
    struct Count(Rc<Cell<Option<u32>>>);

    impl SecureEventInput for Count {
        fn enable(&mut self) -> bool {
            self.0.set(self.0.get().map(|count| count + 1));
            self.0.get().is_some()
        }

        fn disable(&mut self) -> bool {
            self.0.set(self.0.get().map(|count| count.checked_sub(1).unwrap()));
            self.0.get().is_some()
        }
    }

    #[test]
    fn it_is_held_once_until_it_is_released_or_dropped() {
        let count = Count(Rc::new(Cell::new(Some(0))));
        let mut input = SecureInput::with(Box::new(count.clone()));
        input.release();
        assert_eq!((input.is_held(), count.0.get()), (false, Some(0)), "off by default");
        assert!(input.hold() && input.hold());
        assert_eq!(count.0.get(), Some(1), "held once");
        input.release();
        assert_eq!((input.is_held(), count.0.get()), (false, Some(0)));
        assert!(input.hold());
        drop(input);
        assert_eq!(count.0.get(), Some(0));
        let mut refused = SecureInput::with(Box::new(Count::default()));
        assert!(!refused.hold() && !refused.is_held());
    }

    #[link(name = "Carbon", kind = "framework")]
    unsafe extern "C" {}

    /// What the two calls answer, not whether secure input is on: any process can hold it.
    #[test]
    fn the_system_has_both_calls() {
        let mut input = SecureInput::default();
        assert!(input.hold());
        input.release();
        assert!(!input.is_held());
    }
}
