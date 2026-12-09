//! The UI's view of the endpoint (`docs/02` §4, `docs/10` §2): its address for `interprocess`
//! (maintainer decision Q-32: the UI's client is `interprocess`) and the daemon behind a
//! connection, checked to run as the current user, whose process id the status bar's live
//! memory reads (`FR-UI-005`).

use std::io;
use std::path::{Path, PathBuf};

/// Where the daemon of a run directory listens.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum Endpoint {
    /// A Unix domain socket file (Linux, macOS).
    Socket(PathBuf),
    /// A named pipe: the name after `\\.\pipe\` (Windows).
    Pipe(String),
}

/// The endpoint of the daemon of `runtime_dir`.
///
/// # Errors
/// Windows: the OS error of reading the current user's SID (the pipe is named after it).
pub fn endpoint(runtime_dir: &Path) -> io::Result<Endpoint> {
    #[cfg(unix)]
    let endpoint = Endpoint::Socket(runtime_dir.join(super::SOCKET_FILE));
    #[cfg(windows)]
    let endpoint = {
        let _ = runtime_dir; // one daemon per user: the pipe is named after the user, not the dir
        Endpoint::Pipe(super::windows::pipe_basename()?)
    };
    Ok(endpoint)
}

/// The process id of the daemon serving the connected client `stream`, after checking it runs
/// as the current user (`docs/10` §2; on Unix the owner-only run directory already ensures it,
/// the check is defense in depth).
///
/// # Errors
/// [`io::ErrorKind::PermissionDenied`] when another user serves it, or the OS error.
#[cfg(unix)]
pub fn server_pid(stream: std::os::fd::BorrowedFd<'_>) -> io::Result<u32> {
    super::unix::server_pid(stream)
}

/// The process id of the daemon serving the connected client pipe `stream`, after checking it
/// runs as the current user (`docs/10` §2: a pipe of this name created first by another user
/// would receive the nonce and the keystrokes).
///
/// # Errors
/// [`io::ErrorKind::PermissionDenied`] when another user serves it, or the OS error.
#[cfg(windows)]
pub fn server_pid(stream: std::os::windows::io::BorrowedHandle<'_>) -> io::Result<u32> {
    super::windows::server_pid(&stream)
}
