//! What the running daemon can do with projects, by the protocol it speaks.

/// What the running daemon can do with projects.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub(crate) enum Protocol {
    /// Protocol 1.5 or newer: exports and imports too (`ferrum_proto::TRANSFER_MINOR`).
    #[default]
    Transfers,
    /// Protocol 1.3 or newer: every other project message (`ferrum_proto::PROJECTS_MINOR`).
    Projects,
    /// Older: only the 1.0 project messages (create, rename, recolor, icon, sessions).
    Older,
}

impl Protocol {
    /// What a daemon speaking protocol 1.`minor` can do.
    pub(crate) fn of(minor: u16) -> Self {
        if minor >= ferrum_proto::TRANSFER_MINOR {
            Self::Transfers
        } else if minor >= ferrum_proto::PROJECTS_MINOR {
            Self::Projects
        } else {
            Self::Older
        }
    }
}
