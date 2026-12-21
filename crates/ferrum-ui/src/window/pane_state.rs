//! What the window keeps about pane gestures: the last layout's sizes, a divider pressed or
//! hovered, a pane drop under way, the answer to a refused split, a keyboard resize not stored.

use std::time::Instant;

use ferrum_proto::SessionId;

use crate::layout::panes::Sizes;
use crate::panes::{CellLayout, Placement};

/// How the focused pane answers a refused split (`docs/09` §4).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) enum Refusal {
    /// The border shakes; the step it is at.
    Shaking(u8),
    /// Transitions are off (`docs/09` §10–11): the border shows the danger color until the next
    /// key or press.
    Marked,
}

/// Pane gestures under way and what the last layout was made with.
#[derive(Debug, Default)]
pub(crate) struct PaneState {
    /// The last click on a divider that did not move it, for its double-click.
    pub(super) divider_click: Option<(usize, Instant)>,
    /// The divider pressed and its ratio then (a release at another ratio was a drag).
    pub(super) divider_press: Option<(usize, Option<u16>)>,
    /// Where a dragged sidebar session would land on a pane.
    pub(super) drop: Option<(SessionId, SessionId, Placement)>,
    /// The answer to a refused split, while it shows.
    pub(super) refusal: Option<Refusal>,
    /// The divider under the pointer or dragged: drawn in the accent.
    pub(super) hot_divider: Option<usize>,
    /// A keyboard resize not stored yet (stored when its key is released).
    pub(super) resizing: bool,
    /// The sizes and cell layout of the last [`WindowView::prepare`].
    pub(super) laid_out: Option<(Sizes, CellLayout)>,
}
