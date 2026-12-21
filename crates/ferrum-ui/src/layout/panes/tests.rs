//! The pane geometry without a window (`docs/08` §2, UI logic): rectangles, dividers, hit
//! areas, the divider's limits, neighbors and zoom.

use ferrum_project::{Axis, Layout, SessionKey, Side};
use ferrum_proto::SessionId;
use ferrum_render::Rect;

use super::*;
use crate::action::Direction;
use crate::geometry::Point;

const AREA: Rect = Rect::new(100, 50, 1001, 601);
const SIZES: Sizes = Sizes { line: 1, least: (100, 60) };

/// 1 | (2 over 3), each split in half.
fn three() -> Layout {
    let mut layout = Layout::Pane { session: SessionKey(1) };
    assert!(layout.split(SessionKey(1), SessionKey(2), Axis::Horizontal, Side::After));
    assert!(layout.split(SessionKey(2), SessionKey(3), Axis::Vertical, Side::After));
    layout
}

fn laid_out(layout: &Layout) -> Geometry {
    let mut geometry = Geometry::default();
    geometry.lay_out(layout, AREA, SIZES, None);
    geometry
}

fn rect_of(geometry: &Geometry, id: u64) -> Rect {
    geometry.frame_of(SessionId(id)).unwrap().rect
}

#[test]
fn splits_share_the_area_with_one_pixel_dividers() {
    let geometry = laid_out(&three());
    assert_eq!(rect_of(&geometry, 1), Rect::new(100, 50, 500, 601));
    assert_eq!(rect_of(&geometry, 2), Rect::new(601, 50, 500, 300));
    assert_eq!(rect_of(&geometry, 3), Rect::new(601, 351, 500, 300));
    let [outer, inner] = geometry.dividers.as_slice() else { panic!("two dividers") };
    assert_eq!(outer.line, Rect::new(600, 50, 1, 601), "docs/09 §4: 1 px visible");
    assert_eq!(inner.line, Rect::new(601, 350, 500, 1));
    assert_eq!(outer.least, (100, 100), "the right column needs one pane's width");
    assert_eq!(geometry.frame_of(SessionId(3)).unwrap().splits, [Some(0), Some(1)]);
    assert_eq!(hit_area(outer, 4), Rect::new(599, 50, 4, 601), "4 px hit area");
    assert_eq!(geometry.divider_at(Point::new(602, 300), 4), Some(0));
    assert_eq!(geometry.divider_at(Point::new(700, 349), 4), Some(1));
    assert_eq!(geometry.divider_at(Point::new(700, 300), 4), None);
}

#[test]
fn a_divider_moves_within_the_least_sizes_of_both_sides() {
    let geometry = laid_out(&three());
    let outer = geometry.dividers[0];
    assert_eq!(ratio_at(&outer, 100 + 250, 1), Some(250));
    assert_eq!(ratio_at(&outer, 0, 1), Some(100), "the left pane keeps 100 px");
    assert_eq!(ratio_at(&outer, 5_000, 1), Some(900), "the right side keeps 100 px");
    let cramped = Divider { least: (600, 600), ..outer };
    assert_eq!(ratio_at(&cramped, 300, 1), None, "both sides cannot fit");
    assert!(fits_split(rect_of(&geometry, 1), Axis::Horizontal, SIZES));
    assert!(!fits_split(Rect::new(0, 0, 200, 600), Axis::Horizontal, SIZES));
    assert!(fits_split(Rect::new(0, 0, 201, 600), Axis::Horizontal, SIZES));
}

#[test]
fn the_neighbor_is_the_nearest_pane_that_way() {
    let geometry = laid_out(&three());
    let near = |from, direction| geometry.neighbor(SessionId(from), direction).map(|s| s.0);
    assert_eq!(near(1, Direction::Right), Some(2), "the one sharing more of the edge, else first");
    assert_eq!(near(3, Direction::Left), Some(1));
    assert_eq!(near(2, Direction::Down), Some(3));
    assert_eq!(near(3, Direction::Up), Some(2));
    assert_eq!(near(1, Direction::Left), None);
    assert_eq!(near(2, Direction::Right), None);
}

#[test]
fn a_zoomed_pane_fills_the_area_alone() {
    let mut geometry = Geometry::default();
    geometry.lay_out(&three(), AREA, SIZES, Some(SessionId(2)));
    assert_eq!(geometry.frames.len(), 1);
    assert_eq!(rect_of(&geometry, 2), AREA);
    assert_eq!(geometry.dividers, []);
    geometry.lay_out(&three(), AREA, SIZES, Some(SessionId(9)));
    assert_eq!(geometry.frames.len(), 3, "a session without a pane zooms nothing");
}
