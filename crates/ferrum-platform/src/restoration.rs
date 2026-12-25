//! `AppKit`'s restoration of windows, which Ferrum does not use: `winit` asks for none, and what
//! Ferrum keeps of a window (its size and place, the width of the sidebar) is in its own
//! `window.toml` (`docs/02` §8).

#![allow(unsafe_code, reason = "docs/05 §4: a Foundation call, with SAFETY")]

use objc2::rc::Retained;
use objc2::runtime::{AnyClass, AnyObject};
use objc2::{msg_send, sel};
use objc2_core_foundation::{CFBoolean, CFDictionary, CFString, kCFBooleanFalse};

/// The default that says whether `AppKit` saves the state of an app's windows. Apple does not
/// document it: a system that does not know it saves them as before, and a frame that falls on that
/// is late. Nothing else changes: Ferrum works the same either way.
const SETTING: &str = "ApplePersistence";

/// Has `AppKit` not save this app's windows. It does so 30 s after the start and after changes, on
/// the main thread, which waits up to 24 ms for the window server's list of windows: a frame due
/// then is late.
///
/// Only for this process, written nowhere; what the user set for the app wins. For the start,
/// before the event loop.
pub fn turn_off() {
    // SAFETY: an immutable constant of the framework.
    let (Some(defaults), Some(no)) = (defaults(), unsafe { kCFBooleanFalse }) else {
        return; // only slower
    };
    let settings = CFDictionary::<CFString, CFBoolean>::from_slices(
        &[&CFString::from_static_str(SETTING)],
        &[no],
    );
    let settings: *const CFDictionary<CFString, CFBoolean> = &raw const *settings;
    // SAFETY: `-[NSUserDefaults registerDefaults:]` takes an `NSDictionary`, to which a
    // `CFDictionary` is toll-free bridged; it copies the entries.
    unsafe {
        let () = msg_send![&*defaults, registerDefaults: settings.cast::<AnyObject>()];
    }
}

/// What is set for this process: whether `AppKit` saves its windows; `None` when nothing is.
pub fn is_on() -> Option<bool> {
    let key = CFString::from_static_str(SETTING);
    let key: *const CFString = &raw const *key;
    // SAFETY: a lookup by an `NSString`, to which a `CFString` is toll-free bridged; it returns an
    // object of a property list or nil.
    let value: Option<Retained<AnyObject>> =
        unsafe { msg_send![&*defaults()?, objectForKey: key.cast::<AnyObject>()] };
    // SAFETY: an `NSNumber` and an `NSString` have `boolValue`; the check is that this one does.
    value
        .filter(|value| value.class().responds_to(sel!(boolValue)))
        .map(|value| unsafe { msg_send![&*value, boolValue] })
}

/// The settings of this app.
fn defaults() -> Option<Retained<AnyObject>> {
    let class = AnyClass::get(c"NSUserDefaults")?;
    // SAFETY: `+[NSUserDefaults standardUserDefaults]` returns the shared object.
    unsafe { msg_send![class, standardUserDefaults] }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn appkit_is_told_not_to_save_the_windows() {
        assert_eq!(is_on(), None, "it is asked for nothing by itself");
        turn_off();
        assert_eq!(is_on(), Some(false));
    }
}
