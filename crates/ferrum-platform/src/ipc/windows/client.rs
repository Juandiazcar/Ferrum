//! The client end of the named pipe, opened for overlapped I/O so that one thread can block in a
//! read while another writes: on a synchronous handle Windows serializes the two on the shared
//! file object, and a reader waiting for the daemon's answer would block the request it answers.
//! Each direction waits for its own operation with its own event, so the calls stay blocking for
//! the caller. The UI's read ([`read_or_wake`]) also waits for a wake event.

#![allow(unsafe_code, reason = "docs/05 §4: overlapped pipe I/O and events, each with SAFETY")]

use std::cmp::Ordering;
use std::io;
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use std::sync::Arc;
use std::time::Instant;

use windows_sys::Win32::Foundation::{
    ERROR_BROKEN_PIPE, ERROR_IO_PENDING, ERROR_OPERATION_ABORTED, ERROR_PIPE_NOT_CONNECTED, HANDLE,
    WAIT_FAILED, WAIT_OBJECT_0, WAIT_TIMEOUT,
};
use windows_sys::Win32::Storage::FileSystem::{ReadFile, WriteFile};
use windows_sys::Win32::System::IO::{CancelIoEx, GetOverlappedResult, OVERLAPPED};
use windows_sys::Win32::System::Threading::{
    CreateEventW, INFINITE, SetEvent, WaitForMultipleObjects,
};

use crate::ipc::{Readout, Until};

/// One direction of an overlapped pipe handle shared by both directions.
pub(super) struct Half {
    pipe: Arc<std::fs::File>,
    event: OwnedHandle,
}

impl Half {
    /// A direction of `pipe`, which must have been opened with `FILE_FLAG_OVERLAPPED`.
    pub(super) fn new(pipe: Arc<std::fs::File>) -> io::Result<Self> {
        Ok(Self { pipe, event: event(1)? })
    }

    /// Starts one operation with `start` and waits for it; the end of the pipe reads as 0 bytes.
    fn complete(&self, start: impl FnOnce(*mut OVERLAPPED) -> i32) -> io::Result<usize> {
        // SAFETY: OVERLAPPED is plain data; all-zero is its documented initial state.
        let mut overlapped: OVERLAPPED = unsafe { std::mem::zeroed() };
        overlapped.hEvent = self.event.as_raw_handle();
        let mut done = 0;
        let handle = self.pipe.as_raw_handle();
        if start(&raw mut overlapped) == 0 {
            let error = io::Error::last_os_error();
            if error.raw_os_error() != i32::try_from(ERROR_IO_PENDING).ok() {
                return ended(error);
            }
        }
        // SAFETY: `overlapped` lives on this frame until the operation completes (the call waits,
        // `bWait` = TRUE), and `handle` is the handle the operation was started on.
        if unsafe { GetOverlappedResult(handle, &raw const overlapped, &raw mut done, 1) } == 0 {
            return ended(io::Error::last_os_error());
        }
        Ok(usize::try_from(done).unwrap_or(0))
    }
}

/// A closed pipe is the end of the stream, not an error.
fn ended(error: io::Error) -> io::Result<usize> {
    let closed = [ERROR_BROKEN_PIPE, ERROR_PIPE_NOT_CONNECTED];
    if closed.iter().any(|&code| error.raw_os_error() == i32::try_from(code).ok()) {
        return Ok(0);
    }
    Err(error)
}

fn len(buf_len: usize) -> u32 {
    u32::try_from(buf_len).unwrap_or(u32::MAX)
}

impl io::Read for Half {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        let handle = self.pipe.as_raw_handle();
        let (ptr, count) = (buf.as_mut_ptr(), len(buf.len()));
        // SAFETY: `ptr` is valid for `count` writable bytes for the whole operation, which
        // `complete` waits for before `buf` can be used again.
        self.complete(|overlapped| unsafe {
            ReadFile(handle, ptr, count, std::ptr::null_mut(), overlapped)
        })
    }
}

impl io::Write for Half {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        let handle = self.pipe.as_raw_handle();
        let (ptr, count) = (buf.as_ptr(), len(buf.len()));
        // SAFETY: `ptr` is valid for `count` readable bytes for the whole operation, which
        // `complete` waits for.
        let written = self.complete(|overlapped| unsafe {
            WriteFile(handle, ptr, count, std::ptr::null_mut(), overlapped)
        })?;
        if written == 0 && !buf.is_empty() {
            return Err(io::ErrorKind::BrokenPipe.into());
        }
        Ok(written)
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

/// The events of one reader of [`read_or_wake`]: `wake` (auto-reset) is set by a wake and taken
/// by the read it ends; `read` (manual-reset) signals the read's completion.
#[derive(Debug)]
pub(in crate::ipc) struct Waker {
    wake: OwnedHandle,
    read: OwnedHandle,
}

/// A new unnamed event, unsignaled.
fn event(manual_reset: i32) -> io::Result<OwnedHandle> {
    // SAFETY: plain call creating an unnamed event; the result is checked for null.
    let raw = unsafe { CreateEventW(std::ptr::null(), manual_reset, 0, std::ptr::null()) };
    if raw.is_null() {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: a new event handle owned by nobody else.
    Ok(unsafe { OwnedHandle::from_raw_handle(raw) })
}

impl Waker {
    pub(in crate::ipc) fn new() -> io::Result<Self> {
        Ok(Self { wake: event(0)?, read: event(1)? })
    }

    pub(in crate::ipc) fn wake(&self) -> io::Result<()> {
        // SAFETY: `wake` is an open event handle owned by `self`.
        if unsafe { SetEvent(self.wake.as_raw_handle()) } == 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(())
    }
}

/// One overlapped read of `pipe` into `buffer`, ended early by a wake (see `ipc::waker`).
pub(in crate::ipc) fn read_or_wake(
    pipe: &impl AsRawHandle,
    (waker, until): (&Waker, Until<'_>),
    buffer: &mut [u8],
) -> io::Result<Readout> {
    let handle = pipe.as_raw_handle();
    // SAFETY: OVERLAPPED is plain data; all-zero is its documented initial state.
    let mut overlapped: OVERLAPPED = unsafe { std::mem::zeroed() };
    overlapped.hEvent = waker.read.as_raw_handle();
    let (ptr, count) = (buffer.as_mut_ptr(), len(buffer.len()));
    // SAFETY: `ptr` is valid for `count` writable bytes and `overlapped` lives on this frame;
    // both stay in place until the operation completes, which `GetOverlappedResult` below
    // waits for on every path after a successful start.
    let started =
        unsafe { ReadFile(handle, ptr, count, std::ptr::null_mut(), &raw mut overlapped) };
    let mut ended_by = Ended::Read;
    if started == 0 {
        let error = io::Error::last_os_error();
        if error.raw_os_error() != i32::try_from(ERROR_IO_PENDING).ok() {
            return ended(error).map(Readout::Bytes);
        }
        ended_by = wait_read_or_wake(handle, (waker, until), &overlapped);
    }
    let woken = ended_by != Ended::Read;
    let mut done = 0;
    // SAFETY: `overlapped` is the structure of the operation started on `handle`; `bWait` =
    // TRUE returns only once it completed (or was cancelled), so nothing refers to it after.
    if unsafe { GetOverlappedResult(handle, &raw const overlapped, &raw mut done, 1) } == 0 {
        let error = io::Error::last_os_error();
        if woken && error.raw_os_error() == i32::try_from(ERROR_OPERATION_ABORTED).ok() {
            return Ok(if ended_by == Ended::Watched { Readout::Watched } else { Readout::Woken });
        }
        return ended(error).map(Readout::Bytes);
    }
    if ended_by == Ended::Woken {
        // The read completed before the cancel took effect: the wake stays for the next read
        // (a watched event stays signaled by itself).
        waker.wake()?;
    }
    Ok(Readout::Bytes(usize::try_from(done).unwrap_or(0)))
}

/// What ended the wait of a read.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Ended {
    /// The read completed.
    Read,
    /// A wake (or a failed wait, reported as one).
    Woken,
    /// A watched handle was signaled or the deadline passed.
    Watched,
}

/// Waits for `read` (if any), a wake or `until`; the read comes first when several are ready.
fn wait_first(read: Option<HANDLE>, waker: &Waker, until: Until<'_>) -> io::Result<Ended> {
    let wake = waker.wake.as_raw_handle();
    let watches = until.watches.iter().flatten().map(AsRawHandle::as_raw_handle);
    let mut events = [wake; 5];
    let mut count = 0;
    for (slot, event) in events.iter_mut().zip(read.into_iter().chain([wake]).chain(watches)) {
        *slot = event;
        count += 1;
    }
    let which = loop {
        let timeout = until.deadline.map_or(INFINITE, |at| {
            let left = at.saturating_duration_since(Instant::now());
            u32::try_from(left.as_micros().div_ceil(1_000)).unwrap_or(INFINITE).min(INFINITE - 1)
        });
        // SAFETY: the first `count` entries of `events` are open handles (the events owned by
        // `waker`, and the borrowed watched handles, alive for this call); any one ends the wait.
        let which = unsafe { WaitForMultipleObjects(count, events.as_ptr(), 0, timeout) };
        // Windows counts the time in clock ticks, so a wait may end before its deadline.
        let is_early = until.deadline.is_some_and(|at| Instant::now() < at);
        if which != WAIT_TIMEOUT || !is_early {
            break which;
        }
    };
    if which == WAIT_FAILED {
        return Err(io::Error::last_os_error());
    }
    let index = which.wrapping_sub(WAIT_OBJECT_0);
    let wake_index = u32::from(read.is_some());
    Ok(match index.cmp(&wake_index) {
        Ordering::Less => Ended::Read,
        Ordering::Equal => Ended::Woken,
        Ordering::Greater => Ended::Watched, // a watch, or `WAIT_TIMEOUT`
    })
}

/// Waits for a wake or `until` (see `ipc::waker`).
pub(in crate::ipc) fn wait(waker: &Waker, until: Until<'_>) -> io::Result<Readout> {
    let ended = wait_first(None, waker, until)?;
    Ok(if ended == Ended::Watched { Readout::Watched } else { Readout::Woken })
}

/// Waits for the read, a wake or `until`; on anything but the read the read is cancelled.
fn wait_read_or_wake(
    handle: HANDLE,
    (waker, until): (&Waker, Until<'_>),
    overlapped: &OVERLAPPED,
) -> Ended {
    // A failed wait is reported as a wake: the caller cancels the read either way.
    let read = Some(waker.read.as_raw_handle());
    let ended = wait_first(read, waker, until).unwrap_or(Ended::Woken);
    if ended == Ended::Read {
        return ended;
    }
    // SAFETY: `overlapped` is the pending read's structure on `handle`; cancelling only that
    // request. A failure means it already completed, which the caller's wait then reports.
    let _cancelled = unsafe { CancelIoEx(handle, overlapped) };
    ended
}
