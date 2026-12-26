//! `ferrum-platform`: clipboard, directories, single-instance, own-process memory metric and daemon autostart behind traits.
//!
//! Contents so far: [`private_fs`], owner-only file and directory creation (WP-04); [`Dirs`], the
//! per-user directories; [`memory`], freed heap memory back to the OS; [`InstanceLock`] and the handshake nonce file ([`instance`]); and
//! [`default_shell`], the shell without a profile, and [`installed_shells`], those to make one of; and [`ipc`], the daemon's local endpoint (Unix socket or Windows named pipe) with peer checks
//! behind the [`ipc::Listener`] and [`ipc::Connection`] traits (WP-06); [`present`], the window
//! presenter behind the [`present::WindowPresenter`] trait (`softbuffer` on Linux and Windows,
//! `IOSurface`s on macOS, `docs/11` §3); [`clipboard`] (`arboard`; on Linux
//! X11 and Wayland connections served by events), [`clips`] (pasted images
//! saved as PNG files), [`wake_timer`] (one wake-up at a wall-clock time, sleep included), [`end_signal`] (the signals that
//! end the daemon), [`launch`] (URLs and the editor opened as argv arrays) and the X11 pointer
//! at a drop ([`pointer::pointer_in_window`]) (WP-11); [`bell`], the system's alert sound (WP-13). The rest arrives with the
//! work packages that need it (see `docs/spec/docs/12-build-order.md`).
//!
//! Allowed internal dependencies: none (leaf service).
//! Must never depend on: any other ferrum crate; pure crates never import it.

#![deny(unsafe_code)] // docs/05 §4: unsafe only in audited modules, each with `// SAFETY:`

pub mod autostart;
pub mod bell;
pub mod child_output;
pub mod clipboard;
pub mod clips;
mod dirs;
pub mod end_signal;
pub mod instance;
pub mod ipc;
pub mod launch;
pub mod memory;
pub mod pointer;
pub mod present;
pub mod private_fs;
#[cfg(target_os = "macos")]
pub mod restoration;
#[cfg(target_os = "macos")]
pub mod secure_input;
mod shells;
pub mod wake_timer;
#[cfg(windows)]
mod win32;
pub mod window_manager;

pub use dirs::{
    CONFIG_DIR_VAR, DATA_DIR_VAR, Dirs, PORTABLE_MARKER, RUNTIME_DIR_VAR, STATE_DIR_VAR,
    prepare_private_dir,
};
pub use instance::{InstanceLock, LockError};
pub use shells::{InstalledShell, MAX_SHELLS, default_shell, installed_shells};
