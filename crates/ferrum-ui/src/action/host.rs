//! What the window asks of its host besides an [`Action`](super::Action): a pointer shape, a time
//! to wake up, and what becomes of the sessions.

use crate::layout::ResizeEdge;

/// The mouse cursor shape the window should show.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum CursorIcon {
    /// The arrow.
    Default,
    /// A text beam (over the terminal).
    Text,
    /// A pointing hand (buttons).
    Pointer,
    /// A resize arrow for an edge or corner.
    Resize(ResizeEdge),
}

/// What a timer of [`Action::Wake`](super::Action::Wake) is for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum Wake {
    /// Search again: the text changed.
    Search,
    /// List the prompts again for the scrollbars shown: the text changed.
    Marks,
    /// Hide the scrollbars: the last scroll was a while ago.
    Scrollbar,
    /// End the visual bell.
    Bell,
    /// The next step of the dots of sessions that run a command (`FR-UI-015`).
    Spinner,
}

/// What becomes of the sessions when the window closes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Leaving {
    /// They go on in the daemon.
    KeepSessions,
    /// They end.
    EndSessions,
}
