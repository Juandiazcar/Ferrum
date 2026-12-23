//! The images of a session: the one the worker decodes, for which its output waits, and the pixels
//! of those the terminal shows. All sessions share one budget (`Daemon::keep_picture`).

use std::sync::Arc;
use std::sync::atomic::AtomicBool;

use ferrum_vt::{ImageError, ImageJob, Picture};

use crate::worker::CancelOnDrop;

/// The pixels of an image.
struct Held {
    key: u32,
    picture: Picture,
    /// The use counter of the daemon when it was last used.
    used: u64,
}

/// The images of a session.
#[derive(Default)]
pub(crate) struct Pictures {
    held: Vec<Held>,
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

    /// Takes the pixels of the images of `old`, the same terminal with another program.
    pub(crate) fn adopt(&mut self, old: Self) {
        self.held = old.held;
    }

    pub(crate) fn insert(&mut self, key: u32, picture: Picture, used: u64) {
        self.held.push(Held { key, picture, used });
    }

    /// The pixels of image `key`, used now.
    pub(crate) fn get(&mut self, key: u32, used: u64) -> Option<&Picture> {
        let held = self.held.iter_mut().find(|held| held.key == key)?;
        held.used = used;
        Some(&held.picture)
    }

    pub(crate) fn has(&self, key: u32) -> bool {
        self.held.iter().any(|held| held.key == key)
    }

    /// Drops the images `keep` refuses.
    pub(crate) fn retain(&mut self, keep: impl Fn(u32) -> bool) {
        self.held.retain(|held| keep(held.key));
    }

    pub(crate) fn bytes(&self) -> usize {
        self.held.iter().map(|held| held.picture.pixels.len()).sum()
    }

    /// The image used longest ago: when, and its key.
    pub(crate) fn oldest(&self) -> Option<(u64, u32)> {
        self.held.iter().map(|held| (held.used, held.key)).min()
    }
}
