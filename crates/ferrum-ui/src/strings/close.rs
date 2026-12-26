//! The question when the last window closes with sessions running (`window.keep_sessions_on_close`).

/// Its title.
pub const TITLE: &str = "Close Ferrum?";
/// Says what runs and what the buttons do, for one session.
pub const ONE_RUNS: &str = "1 session is running. Kept running, it is here when you open Ferrum again. Settings, Window can answer this for good.";
/// The same for several.
pub const SEVERAL_RUN: &str = "{n} sessions are running. Kept running, they are here when you open Ferrum again. Settings, Window can answer this for good.";
/// The same while the daemon that has the sessions does not answer.
pub const NOT_CONNECTED: &str = "Ferrum is not connected to your sessions now. Kept running, they are here when you open Ferrum again. End sessions waits for the connection, ends them and then closes the window.";
/// The sessions end once there is a connection; until then the window stays.
pub const ENDS_LATER: &str = "Not connected yet: the sessions end when Ferrum is connected. Close again to leave them running.";
/// Told by the next launch when the system ended Ferrum and the sessions could not be ended.
pub const SESSIONS_KEPT: &str =
    "Ferrum could not end your sessions when it closed last time: they are still running.";
/// Closes the window and ends the sessions.
pub const END: &str = "End sessions";
/// Closes the window only.
pub const KEEP: &str = "Keep running";
