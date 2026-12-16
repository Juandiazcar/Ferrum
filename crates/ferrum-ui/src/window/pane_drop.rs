//! A session item dragged from the sidebar over the terminal area (`docs/09` §2: "drop on the
//! terminal area to place it into a split zone (left/right/top/bottom/center swap)"; §4: "Move
//! pane: drag … its sidebar item onto another pane's edge zone"). The pane under the pointer
//! shows where it would land; the release asks `ferrum-app` to place it.

use ferrum_proto::SessionId;
use ferrum_render::Rect;

use super::WindowView;
use crate::action::{Action, Direction};
use crate::geometry::Point;
use crate::panes::Placement;

/// Percent of a whole.
const PERCENT: u64 = 100;

impl WindowView {
    /// The pointer moved during a sidebar drag: the drop zone follows it.
    pub(super) fn drag_over_panes(&mut self, point: Point, out: &mut Vec<Action>) {
        let drop = self.drop_at(point);
        if drop != self.pane_state.drop {
            self.pane_state.drop = drop;
            self.layers.repaint_all = true; // the zone's outline is drawn over the rows
            out.push(Action::Redraw);
        }
    }

    /// Where the dragged session would land at `point`: another pane, on the side the pointer is
    /// nearest, or in its place from its middle. A side the pane has no room for (`docs/09` §4:
    /// 10 × 3 cells each) is no drop.
    fn drop_at(&self, point: Point) -> Option<(SessionId, SessionId, Placement)> {
        let session = self.sidebar.dragged_session(&self.model)?;
        let frame = self.panes.geometry.frame_at(point)?;
        if frame.session == session {
            return None;
        }
        let placement = placement_at(frame.rect, point, self.settings.drop_edge_percent);
        if let Placement::Beside(direction) = placement
            && !self.can_split(frame.session, super::pane_events::axis_of(direction))
        {
            return None;
        }
        Some((session, frame.session, placement))
    }
}

/// The zone of `rect` holding `point`: within `edge_percent` of an edge it splits on the nearest
/// side, inside the edge zones it swaps.
fn placement_at(rect: Rect, point: Point, edge_percent: u8) -> Placement {
    let (width, height) = (u64::from(rect.width.max(1)), u64::from(rect.height.max(1)));
    let (dx, dy) =
        (u64::from(point.x.saturating_sub(rect.x)), u64::from(point.y.saturating_sub(rect.y)));
    let inner = |at: u64, extent: u64| {
        let edge = extent.saturating_mul(u64::from(edge_percent)) / PERCENT;
        at >= edge && at < extent.saturating_sub(edge)
    };
    if inner(dx, width) && inner(dy, height) {
        return Placement::Swap;
    }
    // The nearest edge in shares of the pane (cross-multiplied, no division).
    let sides = [
        (dx.saturating_mul(height), Direction::Left),
        (width.saturating_sub(dx).saturating_mul(height), Direction::Right),
        (dy.saturating_mul(width), Direction::Up),
        (height.saturating_sub(dy).saturating_mul(width), Direction::Down),
    ];
    let nearest = sides.into_iter().min_by_key(|(distance, _)| *distance);
    Placement::Beside(nearest.map_or(Direction::Right, |(_, direction)| direction))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `window.drop_edge_percent`'s default.
    const EDGE: u8 = 25;

    #[test]
    fn the_middle_swaps_and_the_edges_split_on_their_side() {
        let pane = Rect::new(100, 100, 400, 200);
        assert_eq!(placement_at(pane, Point::new(300, 200), EDGE), Placement::Swap);
        assert_eq!(
            placement_at(pane, Point::new(110, 200), EDGE),
            Placement::Beside(Direction::Left)
        );
        assert_eq!(
            placement_at(pane, Point::new(490, 200), EDGE),
            Placement::Beside(Direction::Right)
        );
        assert_eq!(
            placement_at(pane, Point::new(300, 105), EDGE),
            Placement::Beside(Direction::Up)
        );
        assert_eq!(
            placement_at(pane, Point::new(300, 295), EDGE),
            Placement::Beside(Direction::Down)
        );
        // A corner goes to the nearer edge in shares of the pane: 5 % across, 10 % down.
        assert_eq!(
            placement_at(pane, Point::new(120, 120), EDGE),
            Placement::Beside(Direction::Left)
        );
        // 40 % in from the left: a swap with 25 % zones, a split with 45 %.
        assert_eq!(placement_at(pane, Point::new(260, 200), EDGE), Placement::Swap);
        assert_eq!(
            placement_at(pane, Point::new(260, 200), 45),
            Placement::Beside(Direction::Left)
        );
    }
}
