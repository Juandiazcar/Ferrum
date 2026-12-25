//! `AppKit`'s restoration of windows, which Ferrum does not use: it keeps its windows itself
//! (`FR-UI-018`).

#![allow(unsafe_code, reason = "docs/05 §4: a Foundation call, with SAFETY")]

use objc2::msg_send;
use objc2::rc::Retained;
use objc2::runtime::{AnyClass, AnyObject};
use objc2_core_foundation::{CFBoolean, CFDictionary, CFString, kCFBooleanFalse};

/// The default that says whether `AppKit` saves the state of an app's windows.
const SETTING: &str = "ApplePersistence";

/// Has `AppKit` not save this app's windows. It does so 30 s after the start and after changes, on
/// the main thread, which waits up to 24 ms for the window server's list of windows: a frame due
/// then is late.
///
/// Only for this process, written nowhere; what the user set for the app wins. For the start,
/// before the event loop.
pub fn turn_off() {
    // SAFETY: an immutable constant of the framework.
    let (Some(class), Some(no)) = (AnyClass::get(c"NSUserDefaults"), unsafe { kCFBooleanFalse })
    else {
        return; // only slower
    };
    let settings = CFDictionary::<CFString, CFBoolean>::from_slices(
        &[&CFString::from_static_str(SETTING)],
        &[no],
    );
    let settings: *const CFDictionary<CFString, CFBoolean> = &raw const *settings;
    // SAFETY: `+[NSUserDefaults standardUserDefaults]` returns the shared object, and
    // `-registerDefaults:` takes an `NSDictionary`, to which a `CFDictionary` is toll-free bridged;
    // it copies the entries.
    unsafe {
        let defaults: Option<Retained<AnyObject>> = msg_send![class, standardUserDefaults];
        if let Some(defaults) = defaults {
            let () = msg_send![&*defaults, registerDefaults: settings.cast::<AnyObject>()];
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn appkit_is_told_not_to_save_the_windows() {
        turn_off();
        let class = AnyClass::get(c"NSUserDefaults").unwrap();
        let key = CFString::from_static_str(SETTING);
        let key: *const CFString = &raw const *key;
        // SAFETY: the shared defaults, and a lookup by an `NSString`, to which a `CFString` is
        // toll-free bridged; it returns an `NSNumber` or nil.
        let is_on: Option<bool> = unsafe {
            let defaults: Retained<AnyObject> = msg_send![class, standardUserDefaults];
            let value: Option<Retained<AnyObject>> =
                msg_send![&*defaults, objectForKey: key.cast::<AnyObject>()];
            value.map(|value| msg_send![&*value, boolValue])
        };
        assert_eq!(is_on, Some(false));
    }
}
