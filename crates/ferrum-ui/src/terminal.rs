//! The terminal pane: the viewport cache of the attached session, color resolution and the
//! terminal view widget (input, mouse, IME preedit, painting).

mod colors;
mod encoded;
mod grid;
pub(crate) mod images;
mod link_rows;
mod links;
mod preedit;
mod row_uris;
pub(crate) mod view;
mod viewport;

pub use colors::{BoldIsBright, Resolver, ScreenVideo};
pub use links::{Found, Link, Place};
pub use view::{Edge, Held, LinkModifier, TerminalView, Update, WindowFocus};
pub use viewport::{FrameState, ViewportCache, WindowHeader};
