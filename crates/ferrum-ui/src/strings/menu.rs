//! The menu bar of macOS (`docs/11` §3), drawn by the system in its own font.

/// The command that ends the app, there and in the palette.
pub const QUIT: &str = "Quit Ferrum";
/// The app's menu.
pub const APP: &str = "Ferrum";
/// What Ferrum is and its version.
pub const ABOUT: &str = "About Ferrum";
/// Opens the settings.
pub const SETTINGS: &str = "Settings\u{2026}";
/// Keeps the keystrokes from other apps; checked while it is on.
pub const SECURE_ENTRY: &str = "Secure Keyboard Entry";
/// Hides the app.
pub const HIDE: &str = "Hide Ferrum";
/// Hides the other apps.
pub const HIDE_OTHERS: &str = "Hide Others";
/// Shows the hidden apps.
pub const SHOW_ALL: &str = "Show All";
/// The menu of the clipboard.
pub const EDIT: &str = "Edit";
/// Copies the selection.
pub const COPY: &str = "Copy";
/// Pastes the clipboard.
pub const PASTE: &str = "Paste";
/// Selects the text of the input with the keyboard.
pub const SELECT_ALL: &str = "Select All";
/// The menu of the window.
pub const WINDOW: &str = "Window";
/// Minimizes the window.
pub const MINIMIZE: &str = "Minimize";
