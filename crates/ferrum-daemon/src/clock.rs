//! Time as the daemon sees it (`docs/05` §2: `ferrum-daemon` defines `Clock`), so timers (frame
//! pacing, the idle exit, the day of a pasted image) are testable with a fake clock.

use std::time::{Instant, SystemTime};

/// The clocks.
pub trait Clock: Send {
    /// The current instant of the monotonic clock, which may stand still while the computer
    /// sleeps.
    fn now(&self) -> Instant;

    /// The current wall-clock time, which goes on then, and which the user may change.
    fn wall(&self) -> SystemTime;
}

/// The clocks of the OS.
#[derive(Debug, Clone, Copy, Default)]
pub struct SystemClock;

impl Clock for SystemClock {
    fn now(&self) -> Instant {
        Instant::now()
    }

    fn wall(&self) -> SystemTime {
        SystemTime::now()
    }
}
