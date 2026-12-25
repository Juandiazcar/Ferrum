//! The images of a session: the one its program sends, the one the worker decodes, for which its
//! output waits, and the pixels of those the terminal shows. All sessions share one room for them
//! ([`ImageRoom`], `docs/03` §2).

use std::sync::Arc;
use std::sync::atomic::AtomicBool;
use std::time::{Duration, Instant};

use ferrum_vt::{Album, ImageError, ImageJob, ImageRoom, Picture};

use crate::worker::CancelOnDrop;

/// How long an image that is being sent keeps its memory without another piece of it: its program
/// ended, or waits for something else (`docs/10` §3 item 9).
pub(crate) const TRANSFER_TIMEOUT: Duration = Duration::from_secs(5);
/// How long it may take in all, however its pieces come: a program that sends a byte now and then
/// does not keep the room from the other sessions. The largest one takes 1.4 MB of text, for which
/// a line of 25 KB/s is enough.
pub(crate) const TRANSFER_LIMIT: Duration = Duration::from_secs(60);

/// An image on its way.
#[derive(Debug, Clone, Copy)]
struct Transfer {
    /// Which one it is, and what changes with every piece (`Terminal::image_progress`).
    progress: (u32, u32),
    /// When it is given up, unless another piece comes, and then in any case.
    until: Instant,
    end: Instant,
}

/// The images of a session.
#[derive(Default)]
pub(crate) struct Pictures {
    /// `None` until the first one.
    held: Option<Album>,
    transfer: Option<Transfer>,
    /// An image the terminal wants decoded, not yet handed to the worker.
    pub(crate) wanted: Option<ImageJob>,
    /// The one the worker decodes: dropping this stops it.
    decoding: Option<CancelOnDrop>,
    /// What came of it, while the terminal is lent to a reflow.
    pub(crate) decoded: Option<Result<Picture, ImageError>>,
}

impl Pictures {
    /// Whether the session's output waits for an image.
    pub(crate) fn is_busy(&self) -> bool {
        self.wanted.is_some() || self.decoding.is_some() || self.decoded.is_some()
    }

    /// Notes that the worker decodes an image; returns the worker's cancel flag.
    pub(crate) fn begin(&mut self) -> Arc<AtomicBool> {
        self.decoding.insert(CancelOnDrop::default()).flag()
    }

    /// Takes the worker's `result`, unless it is about an image given up.
    pub(crate) fn finish(&mut self, result: Result<Picture, ImageError>, cancel: &Arc<AtomicBool>) {
        if self.decoding.take_if(|decoding| decoding.is(cancel)).is_some() {
            self.decoded = Some(result);
        }
    }

    /// Notes how far the image being sent is, at `now`; `None`: there is none.
    pub(crate) fn sent(&mut self, progress: Option<(u32, u32)>, now: Instant) {
        let known = self.transfer.take();
        self.transfer = progress.map(|progress| match known {
            Some(known) if known.progress == progress => known,
            known => {
                let same = known.filter(|known| known.progress.0 == progress.0);
                let end = same.map_or(now + TRANSFER_LIMIT, |known| known.end);
                Transfer { progress, until: end.min(now + TRANSFER_TIMEOUT), end }
            }
        });
    }

    /// When the image being sent is given up.
    pub(crate) fn transfer_deadline(&self) -> Option<Instant> {
        self.transfer.map(|transfer| transfer.until)
    }

    /// Takes what the terminal of `old` goes on with under another program.
    pub(crate) fn adopt(&mut self, old: Self) {
        (self.held, self.transfer) = (old.held, old.transfer);
    }

    /// Keeps the pixels of image `key` while `room` has the space.
    pub(crate) fn keep(&mut self, key: u32, picture: Picture, room: &ImageRoom) {
        self.held.get_or_insert_with(|| room.album()).keep(key, picture);
    }

    /// Reads the pixels of image `key`, which counts as a use of them; `None` when they are gone.
    pub(crate) fn read<R>(&self, key: u32, read: impl FnOnce(&Picture) -> R) -> Option<R> {
        self.held.as_ref()?.read(key, read)
    }

    /// Bytes of the pixels held.
    #[cfg(test)]
    pub(crate) fn bytes(&self) -> usize {
        self.held.as_ref().map_or(0, Album::bytes)
    }

    /// Whether the session never had a picture.
    pub(crate) fn is_unused(&self) -> bool {
        self.held.is_none()
    }

    pub(crate) fn has(&self, key: u32) -> bool {
        self.held.as_ref().is_some_and(|held| held.has(key))
    }

    /// Drops the images `keep` refuses.
    pub(crate) fn retain(&self, keep: impl Fn(u32) -> bool) {
        if let Some(held) = &self.held {
            held.retain(keep);
        }
    }
}
