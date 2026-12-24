//! A panic where the test says, inside one of the guards (`session::caught`) around code that no
//! port of the daemon can make panic. One per process, as `cargo nextest` runs each test in its own:
//! the guard may be on the worker's thread.

use std::panic::Location;
use std::sync::{Mutex, PoisonError};

/// The name of the file of the guard, and how many calls of its guards pass first.
static NEXT: Mutex<Option<(&str, usize)>> = Mutex::new(None);

/// The guard number `skip` of those reached in `file` panics, once.
pub(crate) fn set(file: &'static str, skip: usize) {
    *NEXT.lock().unwrap_or_else(PoisonError::into_inner) = Some((file, skip));
}

pub(crate) fn has_struck() -> bool {
    NEXT.lock().unwrap_or_else(PoisonError::into_inner).is_none()
}

/// Called inside the guard at `at`.
pub(crate) fn strike(at: &Location<'_>) {
    let mut next = NEXT.lock().unwrap_or_else(PoisonError::into_inner);
    let name = at.file().rsplit(['/', '\\']).next();
    match &mut *next {
        Some((file, skip)) if Some(*file) == name && *skip > 0 => *skip -= 1,
        Some((file, _)) if Some(*file) == name => *next = None,
        _ => return,
    }
    drop(next);
    assert!(!has_struck(), "the panic the test injected at {at}");
}
