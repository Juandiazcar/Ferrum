//! The terminal pane: the viewport cache of the attached session, color resolution and the
//! terminal view widget (input, mouse, IME preedit, painting).

mod colors;
mod encoded;
mod grid;
mod preedit;
mod view;
mod viewport;

pub use colors::{BoldIsBright, Resolver, ScreenVideo};
pub use view::{TerminalView, Update, WindowFocus};
pub use viewport::{FrameState, ViewportCache, WindowHeader};
