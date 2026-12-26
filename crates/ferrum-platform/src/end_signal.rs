//! The signals that end a program (`SIGTERM`, `SIGINT`, `SIGHUP`) as something an event loop waits
//! for, so the daemon wipes its files before it ends (`docs/10` §4). Windows has none for a
//! program without a console: there the source never tells anything.
//!
//! The first one is told; the next one ends the process as if nobody waited. One that was ignored
//! when the process started (`nohup`) stays ignored.

use std::io;

/// Tells of the first signal that asks this process to end.
#[derive(Debug)]
pub struct EndSignals(imp::Source);

impl EndSignals {
    /// Waits for the signals from now on. Once per process: a second one takes them over.
    ///
    /// # Errors
    /// The OS error of creating the source or of setting a handler.
    pub fn watch() -> io::Result<Self> {
        imp::watch().map(Self)
    }

    /// What becomes readable when a signal came; valid while this lives.
    #[cfg(unix)]
    pub fn source(&self) -> std::os::fd::RawFd {
        use std::os::fd::AsRawFd as _;
        self.0.as_raw_fd()
    }
}

#[cfg(windows)]
mod imp {
    pub(super) type Source = ();

    #[allow(clippy::unnecessary_wraps, reason = "the same signature as on Unix")]
    pub(super) fn watch() -> std::io::Result<Source> {
        Ok(())
    }
}

#[cfg(unix)]
#[allow(unsafe_code, reason = "docs/05 §4: sigaction has no safe wrapper; SAFETY below")]
mod imp {
    use std::io;
    use std::os::fd::IntoRawFd as _;
    use std::os::unix::net::UnixStream;
    use std::sync::atomic::{AtomicI32, Ordering};

    pub(super) type Source = UnixStream;

    const SIGNALS: [libc::c_int; 3] = [libc::SIGTERM, libc::SIGINT, libc::SIGHUP];

    /// The end the handler writes to. Never closed: a handler may be running at any time.
    static TELL: AtomicI32 = AtomicI32::new(-1);

    extern "C" fn tell(_signal: libc::c_int) {
        // SAFETY: `write` is async-signal-safe and reads one byte of a static; the descriptor is
        // never closed. It does not block, and three bytes never fill the socket.
        let _written =
            unsafe { libc::write(TELL.load(Ordering::Relaxed), c"!".as_ptr().cast(), 1) };
    }

    pub(super) fn watch() -> io::Result<Source> {
        let (told, tell) = UnixStream::pair()?;
        told.set_nonblocking(true)?;
        tell.set_nonblocking(true)?;
        TELL.store(tell.into_raw_fd(), Ordering::Relaxed);
        SIGNALS.into_iter().try_for_each(handle)?;
        Ok(told)
    }

    /// Has `signal` call [`tell`] once, unless it is ignored.
    fn handle(signal: libc::c_int) -> io::Result<()> {
        // SAFETY: a zeroed `sigaction` is valid (integers and an empty mask); the pointers are to
        // live locals or null, as the call allows; `tell` has the signature of a handler without
        // `SA_SIGINFO` and only does what one may.
        unsafe {
            let mut action: libc::sigaction = std::mem::zeroed();
            if libc::sigaction(signal, std::ptr::null(), &raw mut action) != 0 {
                return Err(io::Error::last_os_error());
            }
            if action.sa_sigaction == libc::SIG_IGN {
                return Ok(());
            }
            action = std::mem::zeroed();
            action.sa_sigaction = tell as extern "C" fn(libc::c_int) as libc::sighandler_t;
            action.sa_flags = libc::SA_RESTART | libc::SA_RESETHAND;
            if libc::sigaction(signal, &raw const action, std::ptr::null_mut()) != 0 {
                return Err(io::Error::last_os_error());
            }
        }
        Ok(())
    }
}
