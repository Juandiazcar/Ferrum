//! `ferrum-ui`: the minimal widget toolkit, layout engine, input mapping and theme application of
//! the `ferrum` window (`docs/02` §7).
//!
//! The crate is pure (`docs/04` §2): it never opens a window, a file or a socket. `ferrum-app`
//! converts windowing events into this crate's events, interprets the [`Action`]s that come back
//! (the command pattern) and paints through `ferrum-render` into a
//! caller-owned pixel buffer.
//!
//! - [`geometry`] and [`layout`]: logical and physical pixels, the window regions, resize edges.
//! - [`Theme`] and [`tokens`]: colors and design tokens, passed down (no globals).
//! - [`input`]: keyboard (legacy and kitty protocol), mouse and focus encoding per terminal mode.
//! - [`Action`], [`Command`] and [`Keymap`]: the action system and the shortcuts of `docs/09` §7.
//! - [`TextInput`]: the one-line text input with IME preedit, selection, clipboard and undo.
//! - [`terminal`]: the viewport cache of the attached session and the terminal view widget.
//!
//! Allowed internal dependencies: ferrum-render, ferrum-proto, ferrum-config, ferrum-project.
//! Must never depend on: ferrum-daemon, ferrum-pty, winit, softbuffer.

#![forbid(unsafe_code)]

mod action;
mod error;
pub mod geometry;
pub mod input;
mod keymap;
pub mod layout;
pub mod strings;
pub mod terminal;
mod text_input;
mod theme;
pub mod tokens;

pub use action::{Action, COMMANDS, Command, CommandInfo, CursorIcon, Direction};
pub use error::UiError;
pub use geometry::{Point, Scale};
pub use keymap::{Keymap, press_of};
pub use text_input::{Preedit, TextInput, TextOutcome};
pub use theme::{ChromeColors, PALETTE_LEN, TerminalColors, Theme};
