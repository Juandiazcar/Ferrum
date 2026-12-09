//! `ferrum-ui`: the minimal widget toolkit, layout engine, input mapping and theme application of
//! the `ferrum` window (`docs/02` §7).
//!
//! The crate is pure (`docs/04` §2): it never opens a window, a file or a socket. `ferrum-app`
//! converts windowing events into this crate's events and paints through `ferrum-render` into a
//! caller-owned pixel buffer.
//!
//! - [`geometry`] and [`layout`]: logical and physical pixels, the window regions, resize edges.
//! - [`Theme`] and [`tokens`]: colors and design tokens, passed down (no globals).
//! - [`input`]: keyboard (legacy and kitty protocol), mouse and focus encoding per terminal mode.
//!
//! Allowed internal dependencies: ferrum-render, ferrum-proto, ferrum-config, ferrum-project.
//! Must never depend on: ferrum-daemon, ferrum-pty, winit, softbuffer.

#![forbid(unsafe_code)]

mod error;
pub mod geometry;
pub mod input;
pub mod layout;
mod theme;
pub mod tokens;

pub use error::UiError;
pub use geometry::{Point, Scale};
pub use theme::{ChromeColors, PALETTE_LEN, TerminalColors, Theme};
