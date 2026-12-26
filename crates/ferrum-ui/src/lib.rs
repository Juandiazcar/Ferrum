//! `ferrum-ui`: the minimal widget toolkit, layout engine, input mapping and theme application of
//! the `ferrum` window (`docs/02` §7).
//!
//! The crate is pure (`docs/04` §2): it never opens a window, a file or a socket. `ferrum-app`
//! converts windowing events into this crate's events, calls `handle`, and interprets the
//! [`Action`]s that come back (the command pattern); painting goes into a caller-owned pixel
//! buffer through `ferrum-render`.
//!
//! - [`geometry`] and [`layout`]: logical and physical pixels, the window regions, resize edges.
//! - [`Theme`] and [`tokens`]: colors and design tokens, passed down (no globals).
//! - [`input`]: keyboard (legacy and kitty protocol), mouse and focus encoding per terminal mode.
//! - [`Action`], [`Command`] and [`Keymap`]: the action system and the shortcuts of `docs/09` §7.
//! - [`TextInput`]: the one-line text input with IME preedit, selection, clipboard and undo.
//! - [`paste`] and [`quote`]: what a paste sends (bracketed paste sanitization, confirmations)
//!   and the shell quoting of dropped and pasted paths (WP-11).
//!
//! Allowed internal dependencies: ferrum-render, ferrum-proto, ferrum-config, ferrum-project.
//! Must never depend on: ferrum-daemon, ferrum-pty, winit, softbuffer.

#![forbid(unsafe_code)]

mod action;
pub mod draw;
pub mod edit;
mod error;
mod fuzzy;
pub mod geometry;
pub mod icons;
pub mod input;
mod keymap;
pub mod layout;
pub mod model;
mod overlay;
mod panes;
pub mod paste;
pub mod quote;
pub mod strings;
pub mod terminal;
mod text_input;
mod theme;
pub mod tokens;
pub mod widgets;
mod window;
mod wrap;

pub use action::{Action, COMMANDS, Command, CommandInfo, CursorIcon, Direction, Leaving, Wake};
pub use error::UiError;
pub use geometry::{Point, Scale};
pub use keymap::{Chords, Keymap, press_of, without_conflicts};
pub use panes::{Placement, session_of};
pub use text_input::{Cap, InputId, Preedit, TextInput, TextOutcome};
pub use theme::{ChromeColors, PALETTE_LEN, TerminalColors, Theme, builtin_theme, builtin_themes};
pub use window::{
    BELL_PULSE, ButtonState, ClipboardExtras, Edit, FocusStop, Notice, SettingsChange, UiEvent,
    WheelDelta, WindowStyle, WindowView, known_limits,
};
