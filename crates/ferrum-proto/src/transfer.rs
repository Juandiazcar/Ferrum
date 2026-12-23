//! The daemon's part of an export or import (protocol 1.5, `FR-DATA-002`, `FR-DATA-003`): it
//! owns the project files and the history, so it copies them out and puts them in place itself.
//! Both sides find the files in the staging directory of the transfer, below the data directory
//! only this user can read; no path travels.

use serde::{Deserialize, Serialize};

/// What `ClientMessage::StageProjects` copies.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[non_exhaustive]
pub enum StageScope {
    /// The project files and their order.
    Projects,
    /// Also every session's history as text (`docs/10` §4: only when the user asked).
    ProjectsAndHistory,
}

/// What `ClientMessage::ImportProjects` does with the projects here.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[non_exhaustive]
pub enum ImportMode {
    /// Add the projects that are not here.
    Merge,
    /// Remove the projects here, closing their sessions, and take the imported ones.
    Replace,
}

/// How a transfer ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[non_exhaustive]
pub enum TransferResult {
    /// Done. An import's new files are in place and the old ones in its backup.
    Done,
    /// The staged files are missing or not valid; nothing changed.
    Refused,
    /// Another transfer runs; nothing changed.
    Busy,
    /// A file could not be written; nothing changed.
    Failed,
}
