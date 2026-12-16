//! What the window keeps about pane gestures: the last layout's sizes and the answer to a
//! refused split.

use crate::layout::panes::Sizes;
use crate::panes::CellLayout;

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
    /// The answer to a refused split, while it shows.
    pub(super) refusal: Option<Refusal>,
    /// The sizes and cell layout of the last [`WindowView::prepare`].
    pub(super) laid_out: Option<(Sizes, CellLayout)>,
}
