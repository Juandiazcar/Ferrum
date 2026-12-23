//! A wake-up of an event loop at a wall-clock time, also when the computer slept past it (a
//! pasted image is a day old, `docs/09` §5): the timeout of a poll counts on the monotonic
//! clock, which stands still during a sleep. The timer does not wake the computer; it fires as
//! soon as the computer is awake at or after its time. It fires once per [`WakeTimer::set`].
//!
//! - Linux: a `timerfd` on `CLOCK_BOOTTIME`, which counts the time asleep.
//! - macOS: a `kqueue` with a one-shot `EVFILT_TIMER` and `NOTE_MACH_CONTINUOUS_TIME`, likewise.
//! - Windows: a waitable timer at an absolute time (the relative ones do not count it).
//!
//! No thread: the caller waits for [`WakeTimer::source`] with what else it waits for. A change of
//! the clock may make it fire early or late (Linux and macOS count the time left when it was
//! set), so the caller compares the time when it wakes.

use std::io;
use std::time::SystemTime;

/// What becomes ready when the timer fires, and stays so until the next [`WakeTimer::set`]: a
/// readable descriptor (Unix).
#[cfg(unix)]
pub type TimerSource = std::os::fd::RawFd;

/// What becomes ready when the timer fires, and stays so until the next [`WakeTimer::set`]: a
/// signaled handle (Windows).
#[cfg(windows)]
pub type TimerSource = std::os::windows::io::RawHandle;

/// One wake-up at a time (see the module documentation).
pub trait WakeTimer: Send {
    /// Fires at `at` (at once when that is past) instead of at the time set before.
    ///
    /// # Errors
    /// The OS error of setting the timer: it then may not fire.
    fn set(&mut self, at: SystemTime) -> io::Result<()>;

    /// What to wait for; valid while the timer lives.
    fn source(&self) -> TimerSource;
}

/// The timer of the running OS, not set.
///
/// # Errors
/// The OS error of creating it.
pub fn wake_timer() -> io::Result<Box<dyn WakeTimer>> {
    Ok(Box::new(imp::Timer::new()?))
}

/// The time left until `at`, never zero (a zero disarms a `timerfd`).
#[cfg(unix)]
fn time_left(at: SystemTime) -> std::time::Duration {
    let left = at.duration_since(SystemTime::now()).unwrap_or_default();
    left.max(std::time::Duration::from_nanos(1))
}

#[cfg(all(unix, not(target_os = "macos")))]
mod imp {
    use std::io;
    use std::os::fd::{AsRawFd, OwnedFd};
    use std::time::SystemTime;

    use rustix::time::{
        Itimerspec, TimerfdClockId, TimerfdFlags, TimerfdTimerFlags, Timespec, timerfd_create,
        timerfd_settime,
    };

    use super::{TimerSource, WakeTimer, time_left};

    pub(super) struct Timer(OwnedFd);

    impl Timer {
        pub(super) fn new() -> io::Result<Self> {
            let flags = TimerfdFlags::CLOEXEC | TimerfdFlags::NONBLOCK;
            Ok(Self(timerfd_create(TimerfdClockId::Boottime, flags)?))
        }
    }

    impl WakeTimer for Timer {
        fn set(&mut self, at: SystemTime) -> io::Result<()> {
            let left = Timespec::try_from(time_left(at)).map_err(io::Error::other)?;
            let once = Itimerspec { it_interval: Timespec::default(), it_value: left };
            timerfd_settime(&self.0, TimerfdTimerFlags::empty(), &once)?;
            Ok(())
        }

        fn source(&self) -> TimerSource {
            self.0.as_raw_fd()
        }
    }
}

#[cfg(target_os = "macos")]
#[allow(unsafe_code, reason = "docs/05 §4: rustix has no flag for a timer that counts sleep")]
mod imp {
    use std::io;
    use std::os::fd::{AsRawFd, OwnedFd};
    use std::time::SystemTime;

    use super::{TimerSource, WakeTimer, time_left};

    pub(super) struct Timer(OwnedFd);

    impl Timer {
        pub(super) fn new() -> io::Result<Self> {
            Ok(Self(rustix::event::kqueue::kqueue()?))
        }

        /// Applies `flags` to the one timer of the queue, `left` nanoseconds from now.
        fn change(&self, flags: u16, left: isize) -> io::Result<()> {
            let change = libc::kevent {
                ident: 0,
                filter: libc::EVFILT_TIMER,
                flags,
                fflags: libc::NOTE_NSECONDS | libc::NOTE_MACH_CONTINUOUS_TIME,
                data: left,
                udata: std::ptr::null_mut(),
            };
            // SAFETY: the queue is open (owned by `self`); one change is read from a live local
            // and no event is written (length 0); its user data is never dereferenced.
            let done = unsafe {
                libc::kevent(
                    self.0.as_raw_fd(),
                    &raw const change,
                    1,
                    std::ptr::null_mut(),
                    0,
                    std::ptr::null(),
                )
            };
            if done == -1 { Err(io::Error::last_os_error()) } else { Ok(()) }
        }
    }

    impl WakeTimer for Timer {
        fn set(&mut self, at: SystemTime) -> io::Result<()> {
            let left = isize::try_from(time_left(at).as_nanos()).unwrap_or(isize::MAX);
            // An expiry nobody took from the queue goes with it; none there is an error to ignore.
            let _absent = self.change(libc::EV_DELETE, 0);
            self.change(libc::EV_ADD | libc::EV_ONESHOT, left)
        }

        fn source(&self) -> TimerSource {
            self.0.as_raw_fd()
        }
    }
}

#[cfg(windows)]
#[allow(unsafe_code, reason = "docs/05 §4: the waitable timer calls, each with SAFETY")]
mod imp {
    use std::io;
    use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
    use std::time::{SystemTime, UNIX_EPOCH};

    use windows_sys::Win32::System::Threading::{
        CREATE_WAITABLE_TIMER_MANUAL_RESET, CreateWaitableTimerExW, SetWaitableTimer,
        TIMER_ALL_ACCESS,
    };

    use super::{TimerSource, WakeTimer};

    /// Seconds from 1601, where Windows counts from, to 1970.
    const UNIX_EPOCH_SECONDS: u128 = 11_644_473_600;

    pub(super) struct Timer(OwnedHandle);

    impl Timer {
        pub(super) fn new() -> io::Result<Self> {
            // SAFETY: default security, no name; the result is checked below.
            let raw = unsafe {
                CreateWaitableTimerExW(
                    std::ptr::null(),
                    std::ptr::null(),
                    CREATE_WAITABLE_TIMER_MANUAL_RESET,
                    TIMER_ALL_ACCESS,
                )
            };
            if raw.is_null() {
                return Err(io::Error::last_os_error());
            }
            // SAFETY: a new handle owned by nobody else.
            Ok(Self(unsafe { OwnedHandle::from_raw_handle(raw) }))
        }
    }

    impl WakeTimer for Timer {
        fn set(&mut self, at: SystemTime) -> io::Result<()> {
            let unix = at.duration_since(UNIX_EPOCH).unwrap_or_default().as_nanos();
            let ticks = unix.div_ceil(100) + UNIX_EPOCH_SECONDS * 10_000_000;
            let due = i64::try_from(ticks).unwrap_or(i64::MAX); // positive: an absolute time
            // SAFETY: the timer is open (owned by `self`), `due` is a live local, no completion
            // routine and so no argument for one.
            let done = unsafe {
                SetWaitableTimer(
                    self.0.as_raw_handle(),
                    &raw const due,
                    0,
                    None,
                    std::ptr::null(),
                    0,
                )
            };
            if done == 0 { Err(io::Error::last_os_error()) } else { Ok(()) }
        }

        fn source(&self) -> TimerSource {
            self.0.as_raw_handle()
        }
    }
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, Instant};

    use super::*;

    /// Waits until the timer fired, at most `limit`; whether it did.
    #[cfg(unix)]
    fn fired(timer: &dyn WakeTimer, limit: Duration) -> bool {
        use std::os::fd::BorrowedFd;

        use rustix::event::{PollFd, PollFlags, Timespec, poll};
        #[allow(unsafe_code, reason = "test code: the timer outlives the borrow")]
        // SAFETY: the descriptor is open while `timer` is borrowed.
        let source = unsafe { BorrowedFd::borrow_raw(timer.source()) };
        let limit = Timespec::try_from(limit).unwrap();
        poll(&mut [PollFd::new(&source, PollFlags::IN)], Some(&limit)).unwrap() > 0
    }

    #[cfg(windows)]
    #[allow(unsafe_code, reason = "test code: one wait call")]
    fn fired(timer: &dyn WakeTimer, limit: Duration) -> bool {
        use windows_sys::Win32::Foundation::WAIT_OBJECT_0;
        use windows_sys::Win32::System::Threading::WaitForSingleObject;
        let limit = u32::try_from(limit.as_millis()).unwrap();
        // SAFETY: the handle is open while `timer` is borrowed.
        unsafe { WaitForSingleObject(timer.source(), limit) == WAIT_OBJECT_0 }
    }

    const LONG: Duration = Duration::from_secs(30);
    const HOUR: Duration = Duration::from_hours(1);

    #[test]
    fn it_fires_at_its_time_once_per_set() {
        let mut timer = wake_timer().unwrap();
        assert!(!fired(&*timer, Duration::ZERO), "not set");
        for _ in 0..2 {
            let start = Instant::now();
            timer.set(SystemTime::now() + Duration::from_millis(50)).unwrap();
            assert!(fired(&*timer, LONG));
            assert!(start.elapsed() >= Duration::from_millis(40), "after its time");
            timer.set(SystemTime::now() + HOUR).unwrap();
            assert!(!fired(&*timer, Duration::ZERO), "the new time is not there yet");
        }
    }

    #[test]
    fn a_time_that_passed_fires_at_once() {
        let mut timer = wake_timer().unwrap();
        for past in [SystemTime::now() - HOUR, SystemTime::UNIX_EPOCH] {
            timer.set(SystemTime::now() + HOUR).unwrap();
            timer.set(past).unwrap();
            assert!(fired(&*timer, LONG));
        }
    }
}
