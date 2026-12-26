//! Every `unsafe` call of the Unix backend (`docs/05` §4: one audited module).

#![allow(unsafe_code, reason = "docs/05 §4: the Unix PTY calls, each with SAFETY")]

use std::ffi::CString;
#[cfg(target_os = "linux")]
use std::os::fd::BorrowedFd;
use std::os::fd::OwnedFd;
use std::os::unix::process::CommandExt;

use super::start::{directory_failed, terminal_failed};

/// Makes the number of `fd` one of `null`, in one step, whoever else uses it.
#[cfg(target_os = "macos")]
pub(super) fn make_null(fd: &OwnedFd, null: &OwnedFd) -> std::io::Result<()> {
    use std::os::fd::AsRawFd;
    // SAFETY: both numbers are open for the whole call, borrowed from their owners. The number of
    // `fd` stays open and owned by `fd`; only what it refers to changes, which no code relies on
    // for memory safety.
    while unsafe { libc::dup2(null.as_raw_fd(), fd.as_raw_fd()) } < 0 {
        let error = std::io::Error::last_os_error();
        if error.kind() != std::io::ErrorKind::Interrupted {
            return Err(error);
        }
    }
    Ok(rustix::io::fcntl_setfd(fd, rustix::io::FdFlags::CLOEXEC)?)
}

/// Duplicates the master descriptor of `master` (close-on-exec) into one this crate owns.
#[cfg(target_os = "linux")]
pub(super) fn duplicate_master(master: &dyn portable_pty::MasterPty) -> std::io::Result<OwnedFd> {
    let fd = master.as_raw_fd().ok_or(std::io::ErrorKind::NotFound)?;
    // SAFETY: `fd` is owned by `master`, which is borrowed for this whole call, so it stays open
    // while the borrowed descriptor exists; the borrow ends before this function returns.
    let borrowed = unsafe { BorrowedFd::borrow_raw(fd) };
    Ok(rustix::io::fcntl_dupfd_cloexec(borrowed, 0)?)
}

/// Makes the child enter `cwd` and become a session leader whose controlling terminal is its
/// standard input (the slave), as a terminal emulator must (`docs/11` §2). `Command` could enter
/// the directory itself, but its error would look like one of the program.
pub(super) fn before_exec(command: &mut std::process::Command, cwd: CString) {
    // SAFETY: the closure runs in the forked child before `exec` and calls only `chdir`, `setsid`
    // and `ioctl(TIOCSCTTY)`, all async-signal-safe system calls; it allocates nothing (the path
    // is a C string already and the errors are numbers) and touches no lock. Descriptor 0 is the
    // slave, installed by `Command` before the closure runs.
    unsafe {
        command.pre_exec(move || {
            rustix::process::chdir(cwd.as_c_str()).map_err(directory_failed)?;
            rustix::process::setsid().map_err(terminal_failed)?;
            rustix::process::ioctl_tiocsctty(rustix::stdio::stdin()).map_err(terminal_failed)
        });
    }
}

/// The processes whose controlling terminal is device `terminal`, from the kernel's process
/// table (`proc_listallpids` and `proc_pidinfo`, the interface macOS offers for it).
#[cfg(target_os = "macos")]
pub(super) fn processes_on_terminal(terminal: u32) -> Vec<u32> {
    use std::ffi::c_int;
    /// Room for processes started between counting and listing.
    const SLACK: usize = 64;
    // SAFETY: a null buffer with size 0 is the documented way to ask for the number of pids.
    let count = unsafe { libc::proc_listallpids(std::ptr::null_mut(), 0) };
    let Ok(count) = usize::try_from(count) else { return Vec::new() };
    let mut pids = vec![0 as libc::pid_t; count + SLACK];
    let bytes = c_int::try_from(pids.len() * size_of::<libc::pid_t>()).unwrap_or(c_int::MAX);
    // SAFETY: `pids` is writable for `bytes` bytes, which is what the call is told it may fill.
    let listed = unsafe { libc::proc_listallpids(pids.as_mut_ptr().cast(), bytes) };
    pids.truncate(usize::try_from(listed).unwrap_or(0));
    pids.into_iter()
        .filter(|&pid| terminal_of(pid) == Some(terminal))
        .filter_map(|pid| u32::try_from(pid).ok())
        .collect()
}

#[cfg(target_os = "macos")]
fn terminal_of(pid: libc::pid_t) -> Option<u32> {
    let size = std::ffi::c_int::try_from(size_of::<libc::proc_bsdinfo>()).ok()?;
    let mut info = std::mem::MaybeUninit::<libc::proc_bsdinfo>::zeroed();
    // SAFETY: `info` is writable for `size` bytes, the size of `proc_bsdinfo` that
    // `PROC_PIDTBSDINFO` fills; a process that is gone makes the call fail, checked below.
    let written = unsafe {
        libc::proc_pidinfo(pid, libc::PROC_PIDTBSDINFO, 0, info.as_mut_ptr().cast(), size)
    };
    // SAFETY: the call filled the whole structure (`written == size`); a zeroed `proc_bsdinfo`
    // (plain integers and byte arrays) is valid in any case.
    (written == size).then(|| unsafe { info.assume_init() }.e_tdev)
}
