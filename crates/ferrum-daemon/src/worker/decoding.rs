//! Decoding images on the worker (FR-TERM-012, FR-TERM-013). An image can take long, and the
//! session that sent it waits for it: every session's image gets [`SLICE`] in turn, between the
//! other jobs, so no image holds up another session. One that takes more than [`TIME_LIMIT`] is
//! given up (`docs/10` §3 item 8).

use std::collections::VecDeque;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use ferrum_proto::SessionId;
use ferrum_vt::{ImageError, ImageJob, Picture};

use super::searching::SLICE;
use super::{Desk, Done};

/// Most time the worker spends on one image. The largest one allowed (64 megapixels) takes about a
/// second on a slow machine.
const TIME_LIMIT: Duration = Duration::from_secs(4);

/// An image for the worker.
pub(crate) struct DecodeJob {
    pub(crate) session: SessionId,
    pub(crate) image: ImageJob,
    pub(crate) cancel: Arc<AtomicBool>,
}

/// An image being decoded and the time spent on it.
struct Decoding {
    job: DecodeJob,
    spent: Duration,
}

/// The images being decoded, the next one first: one per session.
#[derive(Default)]
pub(super) struct Images(VecDeque<Decoding>);

impl Images {
    pub(super) fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    pub(super) fn push(&mut self, job: DecodeJob) {
        self.0.push_back(Decoding { job, spent: Duration::ZERO });
    }

    pub(super) fn clear(&mut self) {
        self.0.clear();
    }
}

/// Decodes for a [`SLICE`]; `None` when there is more to do.
fn work(image: &mut ImageJob) -> Option<Result<Picture, ImageError>> {
    let started = Instant::now();
    while started.elapsed() < SLICE {
        let result = image.step();
        if result.is_some() {
            return result;
        }
    }
    None
}

impl Desk<'_> {
    /// Works on the image that has waited longest.
    pub(super) fn decode_some(&mut self) {
        let Some(Decoding { mut job, mut spent }) = self.images.0.pop_front() else { return };
        if job.cancel.load(Ordering::Acquire) {
            return;
        }
        let started = Instant::now();
        let result = catch_unwind(AssertUnwindSafe(|| work(&mut job.image)));
        spent += started.elapsed();
        let result = match result {
            Ok(Some(result)) => result,
            Ok(None) if spent < TIME_LIMIT => {
                return self.images.0.push_back(Decoding { job, spent });
            }
            Ok(None) => Err(ImageError::Abandoned),
            Err(_) => {
                tracing::error!(session = job.session.0, "decoding an image panicked");
                Err(ImageError::Abandoned)
            }
        };
        let DecodeJob { session, cancel, .. } = job;
        self.report(Done::Decoded { session, result, cancel });
    }
}
