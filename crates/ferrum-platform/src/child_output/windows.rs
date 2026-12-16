//! Windows: stdout is a named pipe (an anonymous one cannot be waited on), whose server end this
//! process reads overlapped; the child gets the client end as an ordinary handle.

#![allow(unsafe_code, reason = "docs/05 §4: the pipe and overlapped-read calls, each with SAFETY")]

use std::fs::File;
use std::io;
use std::os::windows::io::{AsHandle as _, AsRawHandle as _, FromRawHandle as _, OwnedHandle};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};

use windows_sys::Win32::Foundation::{
    ERROR_BROKEN_PIPE, ERROR_HANDLE_EOF, ERROR_IO_INCOMPLETE, ERROR_IO_PENDING, GENERIC_WRITE,
    INVALID_HANDLE_VALUE, WAIT_FAILED,
};
use windows_sys::Win32::Storage::FileSystem::{
    CreateFileW, FILE_FLAG_FIRST_PIPE_INSTANCE, FILE_FLAG_OVERLAPPED, OPEN_EXISTING,
    PIPE_ACCESS_INBOUND, ReadFile,
};
use windows_sys::Win32::System::IO::{CancelIoEx, GetOverlappedResult, OVERLAPPED};
use windows_sys::Win32::System::Pipes::{
    CreateNamedPipeW, PIPE_READMODE_BYTE, PIPE_REJECT_REMOTE_CLIENTS, PIPE_TYPE_BYTE, PIPE_WAIT,
};
use windows_sys::Win32::System::Threading::{CreateEventW, INFINITE, WaitForSingleObject};

use super::{Drained, with_stdout};
use crate::ipc::Watch;

/// Bytes per overlapped read, and the pipe's buffer.
const CHUNK: u32 = 4_096;
/// Pipes made by this process so far: their names are unique with the process id.
static PIPES: AtomicU64 = AtomicU64::new(0);

/// The read in flight: its structure and buffer stay at one address until it completes.
struct Pending {
    overlapped: OVERLAPPED,
    buffer: [u8; CHUNK as usize],
}

pub(super) struct Output {
    server: OwnedHandle,
    event: OwnedHandle,
    pending: Box<Pending>,
    /// A read was started and has not been collected.
    in_flight: bool,
}

// SAFETY: the raw pointers inside `OVERLAPPED` are the event handle and kernel bookkeeping of a
// read owned by this value; handles are usable from any thread, and the structure is touched only
// through `&mut self` (or in `drop`), so moving the value to another thread is sound.
unsafe impl Send for Output {}

impl std::fmt::Debug for Output {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Output").field("in_flight", &self.in_flight).finish_non_exhaustive()
    }
}

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain([0]).collect()
}

fn checked(raw: windows_sys::Win32::Foundation::HANDLE) -> io::Result<OwnedHandle> {
    if raw == INVALID_HANDLE_VALUE || raw.is_null() {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: a new handle owned by nobody else.
    Ok(unsafe { OwnedHandle::from_raw_handle(raw) })
}

pub(super) fn spawn(command: Command) -> io::Result<(Child, Output)> {
    let n = PIPES.fetch_add(1, Ordering::Relaxed);
    let name = wide(&format!(r"\\.\pipe\ferrum-output-{}-{n}", std::process::id()));
    let mode = PIPE_TYPE_BYTE | PIPE_READMODE_BYTE | PIPE_WAIT | PIPE_REJECT_REMOTE_CLIENTS;
    let open = PIPE_ACCESS_INBOUND | FILE_FLAG_OVERLAPPED | FILE_FLAG_FIRST_PIPE_INSTANCE;
    // SAFETY: `name` is NUL-terminated; default security; the result is checked.
    let server = checked(unsafe {
        CreateNamedPipeW(name.as_ptr(), open, mode, 1, CHUNK, CHUNK, 0, std::ptr::null())
    })?;
    // SAFETY: `name` is NUL-terminated; the client end is opened for writing, synchronous; the
    // result is checked.
    let client = checked(unsafe {
        CreateFileW(
            name.as_ptr(),
            GENERIC_WRITE,
            0,
            std::ptr::null(),
            OPEN_EXISTING,
            0,
            std::ptr::null_mut(),
        )
    })?;
    // SAFETY: plain call creating an unnamed manual-reset event; the result is checked.
    let event = checked(unsafe { CreateEventW(std::ptr::null(), 1, 0, std::ptr::null()) })?;
    // The command (and its copy of the client end) is dropped after the spawn: the pipe then
    // ends when the child exits.
    let child = with_stdout(command, Stdio::from(File::from(client))).spawn()?;
    // SAFETY: OVERLAPPED is plain data; all-zero is its documented initial state.
    let overlapped: OVERLAPPED = unsafe { std::mem::zeroed() };
    let pending = Box::new(Pending { overlapped, buffer: [0; CHUNK as usize] });
    let mut output = Output { server, event, pending, in_flight: false };
    output.start()?;
    Ok((child, output))
}

impl Output {
    pub(super) fn watch(&self) -> Watch<'_> {
        self.event.as_handle()
    }

    /// Starts the next overlapped read; `Ok` also when it is pending or the pipe has ended
    /// (collected by `drain`).
    fn start(&mut self) -> io::Result<()> {
        let pending = &mut *self.pending;
        pending.overlapped =
            OVERLAPPED { hEvent: self.event.as_raw_handle(), ..pending.overlapped };
        // SAFETY: the buffer and the structure live in the box, which stays allocated and in
        // place until the read is collected (`drain`) or cancelled and waited for (`drop`).
        let started = unsafe {
            ReadFile(
                self.server.as_raw_handle(),
                pending.buffer.as_mut_ptr(),
                CHUNK,
                std::ptr::null_mut(),
                &raw mut pending.overlapped,
            )
        };
        let error = io::Error::last_os_error();
        let code = error.raw_os_error().and_then(|code| u32::try_from(code).ok());
        if started != 0 || code == Some(ERROR_IO_PENDING) {
            self.in_flight = true;
            return Ok(());
        }
        if matches!(code, Some(ERROR_BROKEN_PIPE | ERROR_HANDLE_EOF)) {
            self.in_flight = false;
            return Ok(());
        }
        Err(error)
    }

    pub(super) fn drain(&mut self, into: &mut Vec<u8>) -> io::Result<Drained> {
        while self.in_flight {
            let mut read = 0;
            // SAFETY: the structure of the read in flight on `server`; `bWait` = FALSE.
            let done = unsafe {
                GetOverlappedResult(
                    self.server.as_raw_handle(),
                    &raw const self.pending.overlapped,
                    &raw mut read,
                    0,
                )
            };
            if done == 0 {
                let error = io::Error::last_os_error();
                let code = error.raw_os_error().and_then(|code| u32::try_from(code).ok());
                return match code {
                    Some(ERROR_IO_INCOMPLETE) => Ok(Drained::More),
                    Some(ERROR_BROKEN_PIPE | ERROR_HANDLE_EOF) => {
                        self.in_flight = false;
                        Ok(Drained::Ended)
                    }
                    _ => Err(error),
                };
            }
            self.in_flight = false;
            let count = usize::try_from(read).unwrap_or(0);
            into.extend_from_slice(self.pending.buffer.get(..count).unwrap_or_default());
            self.start()?;
        }
        Ok(Drained::Ended)
    }
}

impl Drop for Output {
    fn drop(&mut self) {
        if !self.in_flight {
            return;
        }
        let handle = self.server.as_raw_handle();
        let overlapped = &raw const self.pending.overlapped;
        let mut read = 0;
        // SAFETY: cancels the read in flight on `handle`, then waits for it to end (`bWait` =
        // TRUE) so the box is freed only after the system is done with it.
        unsafe {
            let _cancelled = CancelIoEx(handle, overlapped);
            let _ended = GetOverlappedResult(handle, overlapped, &raw mut read, 1);
        }
    }
}

pub(super) fn wait(watch: Watch<'_>) -> io::Result<()> {
    // SAFETY: a live handle borrowed for the call.
    if unsafe { WaitForSingleObject(watch.as_raw_handle(), INFINITE) } == WAIT_FAILED {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}
