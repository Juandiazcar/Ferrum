//! What a search finds (`FR-TERM-015`).

use serde::{Deserialize, Serialize};

use crate::types::Point;

/// How a search ended (protocol 1.5).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[non_exhaustive]
pub enum FindOutcome {
    /// Every match is listed.
    Complete,
    /// There are older matches than the ones listed.
    Truncated,
    /// The regular expression is invalid or needs too much memory.
    InvalidPattern,
}

/// One match of a [`DaemonMessage::Matches`](crate::DaemonMessage): from its first cell to the cell
/// after its last one (on the last one's line), by stable line numbers.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct StableMatch {
    /// Line of the first cell.
    pub line: u64,
    /// Column of the first cell.
    pub col: u16,
    /// Line of the last cell.
    pub end_line: u64,
    /// The column after the last cell.
    pub end_col: u16,
}

/// One match of a search: from `start` to `end` (exclusive column), in the line coordinates of
/// [`Point`] at the time of the search.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct SearchMatch {
    /// First cell.
    pub start: Point,
    /// The cell after the last one, on the line of the last one.
    pub end: Point,
}
