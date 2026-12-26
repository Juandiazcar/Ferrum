//! Protocol versioning (`docs/02` §4, `docs/06` §7): a major bump is incompatible and refused;
//! minor versions only add messages, and two peers talk at the lower of their minors.

use std::fmt;

use serde::{Deserialize, Serialize};

use crate::error::ProtoError;

/// A protocol version.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct ProtocolVersion {
    /// Incompatible changes.
    pub major: u16,
    /// Additive changes within a major version.
    pub minor: u16,
}

/// The version this build speaks: 1.0 was the first protocol; 1.1 adds `SearchResults`,
/// `FileSetAside`, the failed session state (`SessionEvent::Failed`, `SessionStatus::Failed`) and
/// `SessionEvent::SpillDisabled`; 1.2 adds `HistoryWindow` (history rows of a scroll position
/// addressed with `u32` and the history's length, so scrollback past 65 535 lines can be shown);
/// 1.3 adds the project messages of the sidebar (`NewProject`, `RemoveProject`, `OpenProject`,
/// `QuickTerminal`, `DuplicateLayout`, `ProjectChange::SetRoots`, `ProjectEvent::Removed`),
/// `SessionEvent::Started`, and `Answered` (the end of a client's request); 1.4 adds the
/// selection and the clipboard (`ScreenTop`, `SelectStable`, `Selection`, `CopySelection` and
/// `SelectionText`, the soft-wrapped mark of a row (`RowBlock`), OSC 52's `Clipboard` and
/// `ClipboardReply`); 1.5 adds the search by stable lines and the prompt marks (`Find` and
/// `Matches`, `ListPrompts` and `Prompts`), `RefreshCwd` and the daemon's part of an export or
/// import (`StageProjects`, `ImportProjects`, `Transferred`); 1.6 adds the images (`Images`,
/// `GetImage` and `ImageData`, `CellSize`, [`Attrs::IMAGE`](crate::Attrs)); 1.7 adds
/// `ReloadSettings` and the startup recipes in the settings (`GetRecipe`, `SetRecipe` and
/// `Recipe`); 1.8 adds why a session could not start (`SessionEvent::StartFailed`) and whether its
/// shell runs a command (`SessionEvent::Command`); 1.9 adds `EndSessions`; 1.10 adds which program a
/// session runs (`SessionEvent::Program`).
pub const PROTOCOL_VERSION: ProtocolVersion = ProtocolVersion { major: 1, minor: 10 };

/// The first minor version with [`DaemonMessage::HistoryWindow`](crate::DaemonMessage).
pub const HISTORY_WINDOW_MINOR: u16 = 2;

/// The first minor version with the messages 1.3 adds (see [`PROTOCOL_VERSION`]). A peer that
/// negotiated less never receives them: the daemon leaves them out, the UI falls back to the 1.0
/// messages.
pub const PROJECTS_MINOR: u16 = 3;

/// The first minor version with the messages 1.4 adds (see [`PROTOCOL_VERSION`]). The daemon
/// never sends a selection before it, so the UI selects nothing (it has no `ScreenTop` to number
/// its rows by); OSC 52 requests are dropped as before.
pub const CLIPBOARD_MINOR: u16 = 4;

/// The first minor version with the search, prompt and `RefreshCwd` messages (see
/// [`PROTOCOL_VERSION`]). Before it the UI neither searches nor jumps to prompts, and the daemon
/// ignores the requests.
pub const SEARCH_MINOR: u16 = 5;

/// The first minor version with the export and import messages (see [`PROTOCOL_VERSION`]). An
/// older daemon closes the connection on them, so the UI does not offer an export or import.
pub const TRANSFER_MINOR: u16 = 5;

/// The first minor version with the messages 1.6 adds (see [`PROTOCOL_VERSION`]). Before it the
/// daemon announces no image and leaves [`Attrs::IMAGE`](crate::Attrs) out of the rows.
pub const IMAGES_MINOR: u16 = 6;

/// The first minor version with `ReloadSettings` and the messages of a project's recipe. An older
/// daemon reads the settings only when it starts and at an import, and tells no recipe.
pub const SETTINGS_MINOR: u16 = 7;

/// The first minor version with `SessionEvent::StartFailed` and `SessionEvent::Command`. Before
/// it a session that could not start is only an exited one without a code.
pub const SESSION_STATE_MINOR: u16 = 8;

/// The first minor version with `EndSessions`. An older daemon closes the connection on it, so
/// the UI closes session after session there and looks for a moment whether another one starts.
pub const END_SESSIONS_MINOR: u16 = 9;

/// The first minor version with `SessionEvent::Program`. Before it the UI does not know what shell
/// a session runs, and pastes only paths that every shell reads the same.
pub const PROGRAM_MINOR: u16 = 10;

impl ProtocolVersion {
    /// The version both sides use: same major, the lower minor. A peer never sends a message
    /// that is newer than the negotiated minor.
    ///
    /// # Errors
    ///
    /// [`ProtoError::VersionMismatch`] when the majors differ: the UI refuses the daemon and
    /// offers to restart it (`docs/06` §7).
    ///
    /// ```
    /// use ferrum_proto::ProtocolVersion;
    /// let ours = ProtocolVersion { major: 1, minor: 4 };
    /// let theirs = ProtocolVersion { major: 1, minor: 1 };
    /// assert_eq!(ours.negotiate(theirs)?, theirs);
    /// assert!(ours.negotiate(ProtocolVersion { major: 2, minor: 0 }).is_err());
    /// # Ok::<(), ferrum_proto::ProtoError>(())
    /// ```
    pub fn negotiate(self, theirs: Self) -> Result<Self, ProtoError> {
        if self.major == theirs.major {
            Ok(Self { major: self.major, minor: self.minor.min(theirs.minor) })
        } else {
            Err(ProtoError::VersionMismatch { ours: self, theirs })
        }
    }
}

impl fmt::Display for ProtocolVersion {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}.{}", self.major, self.minor)
    }
}
