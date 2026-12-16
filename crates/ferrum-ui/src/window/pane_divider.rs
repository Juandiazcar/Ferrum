//! Dividers (`docs/09` §4: "resize by dragging the divider (4 px hit area, 1 px visible),
//! double-click divider to equalize"): the resize arrow and the accent look over one, the drag
//! that previews the ratio, and the double-click, counted only from presses that did not move
//! the divider.

use ferrum_project::Axis;

use super::{Capture, WindowView};
use crate::action::Action;
use crate::geometry::Point;
use crate::layout::ResizeEdge;
use crate::layout::panes as geometry;
use crate::widgets::Click;

impl WindowView {
    /// The resize arrow over a divider's 4 px hit area (`docs/09` §4).
    pub(super) fn divider_edge(&self, point: Point) -> Option<ResizeEdge> {
        let hit = self.spec.scale.px(geometry::DIVIDER_HIT);
        let index = self.panes.geometry.divider_at(point, hit)?;
        Some(match self.panes.geometry.dividers.get(index)?.axis {
            Axis::Horizontal => ResizeEdge::East,
            Axis::Vertical => ResizeEdge::South,
        })
    }

    /// The divider under `point` (or the one dragged) shows in the accent, the hover and
    /// pressed look of `docs/09` §10; `None` clears it (the pointer left, or an overlay or a
    /// sidebar drag has it).
    pub(super) fn hover_divider(&mut self, point: Option<Point>, out: &mut Vec<Action>) {
        let hit = self.spec.scale.px(geometry::DIVIDER_HIT);
        let hot = match (self.capture, point) {
            (Some(Capture::Divider(index)), Some(_)) => Some(index),
            (_, point) => point.and_then(|point| self.panes.geometry.divider_at(point, hit)),
        };
        if hot != self.pane_state.hot_divider {
            self.pane_state.hot_divider = hot;
            out.push(Action::Redraw);
        }
    }

    /// A left press on a divider starts dragging it; `false` elsewhere.
    pub(super) fn divider_pressed(&mut self, point: Point) -> bool {
        let hit = self.spec.scale.px(geometry::DIVIDER_HIT);
        let Some(index) = self.panes.geometry.divider_at(point, hit) else { return false };
        self.capture = Some(Capture::Divider(index));
        let ratio = self.panes.tree().and_then(|tree| tree.ratio(index));
        self.pane_state.divider_press = Some((index, ratio));
        true
    }

    /// The pointer drags divider `index` to `point`: the split's ratio follows, both sides kept
    /// at 10 × 3 cells or more.
    pub(super) fn drag_divider(&mut self, index: usize, point: Point, out: &mut Vec<Action>) {
        let Some(divider) = self.panes.geometry.dividers.get(index).copied() else { return };
        let Some((sizes, _)) = self.pane_state.laid_out else { return };
        let position = match divider.axis {
            Axis::Horizontal => point.x,
            Axis::Vertical => point.y,
        };
        self.set_ratio(index, geometry::ratio_at(&divider, position, sizes.line), out);
    }

    /// A press on divider `index` ended. A drag (the ratio moved) is stored; a click that did
    /// not move it, within the double-click time of the previous such click on the same divider,
    /// equalizes the panes (`docs/09` §4).
    pub(super) fn divider_released(&mut self, index: usize, click: Click, out: &mut Vec<Action>) {
        let pressed = self.pane_state.divider_press.take();
        let now = self.panes.tree().and_then(|tree| tree.ratio(index));
        let dragged = pressed.is_none_or(|(at, ratio)| at != index || ratio != now);
        let last = self.pane_state.divider_click.take();
        if dragged {
            self.save_layout(out);
            return;
        }
        let double = last.is_some_and(|(at_index, at)| {
            at_index == index
                && click.at.saturating_duration_since(at) <= self.settings.double_click
        });
        if double {
            if let Some(tree) = self.panes.tree_mut() {
                tree.equalize();
            }
            out.push(Action::Redraw);
            self.save_layout(out);
        } else {
            self.pane_state.divider_click = Some((index, click.at));
        }
    }
}
