//! Linux: the clipboard of the Wayland compositor when it has a data-control protocol, else the X
//! server's (on Wayland through `XWayland`, whose clipboard the compositor keeps the same).

use std::io;
use std::time::Instant;

use super::wayland::Wayland;
use super::x11::X11;
use super::{Board, Clipboard, Content, Finished, Images};
use crate::ipc::Watch;

/// A clipboard over a connection, which may be lost.
pub(super) trait Backend: Clipboard {
    /// Whether the connection is lost: every read was failed, and nothing works any more.
    fn is_broken(&self) -> bool;
}

/// The system clipboard. The texts copied from Ferrum are served from here for as long as it
/// lives and is waited for (see [`Clipboard`]).
#[derive(Default)]
pub struct SystemClipboard {
    backend: Option<Box<dyn Backend>>,
}

impl std::fmt::Debug for SystemClipboard {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SystemClipboard").field("open", &self.backend.is_some()).finish()
    }
}

/// Connects to the display server.
fn connect() -> io::Result<Box<dyn Backend>> {
    let wayland = match Wayland::connect() {
        Ok(wayland) => return Ok(Box::new(wayland)),
        Err(error) => error,
    };
    if std::env::var_os("DISPLAY").is_none() {
        return Err(wayland);
    }
    tracing::debug!(error = %wayland, "no Wayland clipboard; the X server's is used");
    Ok(Box::new(X11::connect()?))
}

impl SystemClipboard {
    /// The connection, opened on first use and again after it was lost.
    fn open(&mut self) -> Option<&mut dyn Backend> {
        if self.backend.is_none() {
            match connect() {
                Ok(backend) => self.backend = Some(backend),
                Err(error) => tracing::warn!(%error, "the clipboard is not available"),
            }
        }
        Some(self.backend.as_mut()?.as_mut())
    }
}

impl Clipboard for SystemClipboard {
    fn read(&mut self, token: u64, board: Board, images: Images) -> Option<Content> {
        match self.open() {
            Some(backend) => backend.read(token, board, images),
            None => Some(Content::Failed),
        }
    }

    fn write(&mut self, board: Board, text: &str) -> bool {
        self.open().is_some_and(|backend| backend.write(board, text))
    }

    fn watch(&self) -> Option<Watch<'_>> {
        self.backend.as_ref()?.watch()
    }

    fn deadline(&self) -> Option<Instant> {
        self.backend.as_ref()?.deadline()
    }

    fn advance(&mut self) -> Vec<Finished> {
        let Some(backend) = &mut self.backend else { return Vec::new() };
        let finished = backend.advance();
        if backend.is_broken() {
            self.backend = None;
        }
        finished
    }
}
