//! What a pane says of a session with no program (`docs/09` §12).

/// The program ended; [`CODE`] is its exit code.
pub const EXITED_CODE: &str = "Process exited (code {code})";
/// The exit code's place in [`EXITED_CODE`].
pub const CODE: &str = "{code}";
/// The program ended and its code is not known.
pub const EXITED: &str = "Process exited";
/// A signal ended the program.
pub const KILLED: &str = "Process killed";
/// Ferrum could not go on with the session (`docs/02` §10).
pub const FAILED: &str = "Session failed";
/// The program never ran; [`REASON`] is why.
pub const NOT_STARTED: &str = "The shell did not start: {reason}";
/// The reason's place in [`NOT_STARTED`].
pub const REASON: &str = "{reason}";
/// Button: starts the program again.
pub const RESTART: &str = "Restart";
/// Button: starts a program that did not start.
pub const RETRY: &str = "Retry";
/// Button: closes the session.
pub const CLOSE: &str = "Close";
/// Button: the settings of the session's profile.
pub const EDIT_PROFILE: &str = "Edit profile";
/// Command title.
pub const RESTART_SESSION: &str = "Restart ended session";
