//! The jobs about files: pasted images, project files, and the slices of an export or import.

use std::time::SystemTime;

use ferrum_scrollback::ChunkSealer;
use ferrum_vt::Reflowed;

use super::Done;
use crate::clip_sweep::ClipSweep;
use crate::history::{Dump, Replay};
use crate::projects::Write;
use crate::session::caught;
use crate::transfer::{self, Import, ImportError};

pub(super) fn run_sweep(sweep: &dyn ClipSweep, now: SystemTime) -> Done {
    let _span = tracing::debug_span!("clip_sweep").entered();
    let next = caught(|| sweep.sweep(now));
    if next.is_err() {
        tracing::error!("removing old clips panicked");
    }
    Done::Swept(next.unwrap_or_default())
}

pub(super) fn advance_dump(mut dump: Box<Dump>) -> std::io::Result<Option<Box<Dump>>> {
    let ended = caught(|| dump.advance()).unwrap_or_else(|_| {
        tracing::error!("writing a history panicked");
        Err(std::io::ErrorKind::Other.into())
    })?;
    Ok((!ended).then_some(dump))
}

pub(super) fn advance_import(mut import: Box<Import>) -> Done {
    let _span = tracing::info_span!("import").entered();
    // A panic in the middle leaves the plan of the moves: the next start undoes them.
    let advanced = caught(|| import.advance()).unwrap_or_else(|_| {
        tracing::error!("an import panicked");
        Err(ImportError::Io(std::io::ErrorKind::Other.into()))
    });
    match advanced {
        Ok(None) => Done::Importing(import),
        Ok(Some(imported)) => Done::Imported(Ok(Box::new(imported))),
        Err(error) => Done::Imported(Err(error)),
    }
}

pub(super) fn advance_replay(mut replay: Box<Replay>, sealer: &mut ChunkSealer) -> Done {
    let ended = caught(|| replay.advance(sealer));
    if matches!(ended, Ok(Ok(false))) {
        return Done::Replaying(replay);
    }
    let Replay { session, term, loan, path, .. } = *replay;
    transfer::remove_history(&path);
    match ended {
        Ok(Ok(_)) => {}
        Ok(Err(error)) => tracing::error!(kind = ?error.kind(), "an imported history was cut"),
        Err(_) => {
            tracing::error!(session = session.0, "an imported history panicked");
            return Done::Returned { session, loan, term: None, reflowed: Reflowed::Complete };
        }
    }
    Done::Returned { session, loan, term: Some(term), reflowed: Reflowed::Complete }
}

/// Whether it is stored; a failure is logged.
pub(crate) fn save(write: &Write) -> bool {
    let saved = ferrum_config::store::write_atomic(&write.path, write.text.as_bytes());
    if let Err(error) = &saved {
        tracing::error!(kind = error.kind(), "a project file could not be saved");
    }
    saved.is_ok()
}

pub(super) fn remove(path: &std::path::Path) {
    match std::fs::remove_file(path) {
        // Never written (removed right after its creation): nothing to delete.
        Err(error) if error.kind() != std::io::ErrorKind::NotFound => {
            tracing::error!(kind = ?error.kind(), "a project file could not be deleted");
        }
        _ => {}
    }
}
