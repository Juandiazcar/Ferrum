//! What the window keeps about pane gestures: the last layout's sizes, a divider pressed or
//! hovered, a pane drop under way, the answer to a refused split, a keyboard resize not stored.

use std::time::Instant;

use ferrum_proto::SessionId;
use ferrum_render::font::CellMetrics;

use super::WindowView;
use crate::layout::panes::{self as pane_geometry, Sizes};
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
    /// The session whose bell pulses its pane's border (`bell.rs`).
    pub(super) ringing: Option<SessionId>,
    /// The divider under the pointer or dragged: drawn in the accent.
    pub(super) hot_divider: Option<usize>,
    /// The pane under the pointer, which shows its `…` (`pane_more.rs`).
    pub(super) over: Option<SessionId>,
    /// The pointer is on that `…`.
    pub(super) is_on_more: bool,
    /// A keyboard resize not stored yet (stored when its key is released).
    pub(super) resizing: bool,
    /// The sizes and cell layout of the last [`WindowView::prepare`].
    pub(super) laid_out: Option<(Sizes, CellLayout)>,
}

impl WindowView {
    /// How a grid sits in a pane at the current scale.
    pub(super) fn cell_layout(&self, metrics: CellMetrics) -> CellLayout {
        let scale = self.spec.scale;
        let padding = (scale.px(self.settings.padding.0), scale.px(self.settings.padding.1));
        let border = scale.line(u32::from(self.settings.chrome.focus_border.get()));
        CellLayout { metrics, padding, border }
    }

    /// The divider line and the smallest pane (`docs/09` §4: 10 × 3 cells) in physical pixels.
    pub(super) fn pane_sizes(&self, cell: CellLayout) -> Sizes {
        let frame = |cells: u32, cell_px: u32, pad: u32| {
            let edges = pad.saturating_add(cell.border).saturating_mul(2);
            cells.saturating_mul(cell_px).saturating_add(edges)
        };
        let metrics = cell.metrics;
        Sizes {
            line: self.spec.scale.line(pane_geometry::DIVIDER_LINE),
            least: (
                frame(pane_geometry::MIN_PANE_COLS, metrics.width, cell.padding.0),
                frame(pane_geometry::MIN_PANE_ROWS, metrics.height, cell.padding.1),
            ),
        }
    }
}
