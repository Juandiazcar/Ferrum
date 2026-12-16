//! What the window keeps about its panes besides the panes themselves: the sizes and cell
//! layout of the last layout.

use crate::layout::panes::Sizes;
use crate::panes::CellLayout;

/// The panes' state kept by the window.
#[derive(Debug, Default)]
pub(crate) struct PaneState {
    /// The sizes and cell layout of the last [`WindowView::prepare`](super::WindowView::prepare).
    pub(super) laid_out: Option<(Sizes, CellLayout)>,
}
