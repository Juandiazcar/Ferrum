//! The gate `cargo xtask idle` tells the threads of Windows from those of Ferrum
//! (`ferrum-daemon/tests/support/activity.rs`). Here, since a timer in the pool takes `unsafe`.

#![cfg(windows)]
#![allow(clippy::unwrap_used, unsafe_code, reason = "test code: a timer in the thread pool")]

#[path = "../../ferrum-daemon/tests/support/activity.rs"]
mod activity;

use std::ffi::c_void;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{Receiver, SyncSender, sync_channel};
use std::time::Duration;

use activity::{Maker, activity};
use windows_sys::Win32::Foundation::FILETIME;
use windows_sys::Win32::System::Threading::{
    CloseThreadpoolTimer, CreateThreadpoolTimer, PTP_CALLBACK_INSTANCE, PTP_TIMER,
    SetThreadpoolTimer, WaitForThreadpoolTimerCallbacks,
};

/// Wake-ups made: more than what else may happen in the process meanwhile.
const TIMES: u64 = 200;
const EVERY_MS: u32 = 1;

static FIRED: AtomicU64 = AtomicU64::new(0);

unsafe extern "system" fn fired(_: PTP_CALLBACK_INSTANCE, _: *mut c_void, _: PTP_TIMER) {
    FIRED.fetch_add(1, Ordering::Relaxed);
}

/// Runs a timer of the pool until it fired [`TIMES`].
fn wake_the_pool() {
    let now = FILETIME { dwLowDateTime: 0, dwHighDateTime: 0 };
    // SAFETY: `fired` has the signature asked for and reads no context; checked below.
    let timer =
        unsafe { CreateThreadpoolTimer(Some(fired), std::ptr::null_mut(), std::ptr::null()) };
    assert_ne!(timer, 0, "no timer");
    // SAFETY: the timer is open and `now` outlives the call.
    unsafe { SetThreadpoolTimer(timer, &raw const now, EVERY_MS, 0) };
    while FIRED.load(Ordering::Relaxed) < TIMES {
        std::thread::yield_now();
    }
    // SAFETY: the timer is open; it is stopped, its callbacks are over, then it is closed once.
    unsafe {
        SetThreadpoolTimer(timer, std::ptr::null(), 0, 0);
        WaitForThreadpoolTimerCallbacks(timer, 1);
        CloseThreadpoolTimer(timer);
    }
}

/// A thread of ours with a timer: it wakes [`TIMES`] each time it is asked to, and lives on.
fn timer_thread(asked: &Receiver<()>, done: &SyncSender<()>) {
    while asked.recv().is_ok() {
        for _ in 0..TIMES {
            std::thread::park_timeout(Duration::from_millis(1));
        }
        done.send(()).unwrap();
    }
}

#[test]
fn a_timer_of_ours_is_not_taken_for_one_of_the_system() {
    let ((ask, asked), (done, is_done)) = (sync_channel(1), sync_channel(1));
    let thread = std::thread::spawn(move || timer_thread(&asked, &done));
    let look = || activity(std::process::id());

    let start = look();
    ask.send(()).unwrap();
    is_done.recv().unwrap();
    let after_ours = look();
    let ours = after_ours.wakes_since(&start, Maker::Ferrum);
    assert!(ours >= TIMES, "a thread of ours woke {ours} times");

    wake_the_pool();
    let after_pool = look();
    let system = after_pool.wakes_since(&after_ours, Maker::System);
    assert!(system >= TIMES / 2, "the pool woke {system} times");
    drop(ask);
    thread.join().unwrap();
}
