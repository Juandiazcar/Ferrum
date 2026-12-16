//! Where the panes of a layout go (`docs/09` §4): a pure function from the split tree and the
//! terminal area to pane frames and dividers, plus the questions the window asks of them (the
//! divider under the pointer, the pane in a direction, how far a divider may move).
//!
//! A split gives its first child `ratio` per mille of its extent minus the divider's 1 px line,
//! the line follows, the second child takes the rest. The walk recurses: layouts come from the
//! daemon or from edits that keep them within [`ferrum_project::MAX_LAYOUT_DEPTH`].
//! Nothing here allocates once the output vectors hold a layout's panes (`docs/03` §3 rule 8).

use ferrum_project::{Axis, Layout, RATIO_SCALE};
use ferrum_proto::SessionId;
use ferrum_render::Rect;

use crate::action::Direction;
use crate::geometry::Point;

/// Visible width of a divider in logical pixels (`docs/09` §4: "1 px visible").
pub const DIVIDER_LINE: u32 = 1;
/// Hit area of a divider in logical pixels (`docs/09` §4: "4 px hit area").
pub const DIVIDER_HIT: u32 = 4;
/// Narrowest pane in cells (`docs/09` §4: "Min pane size: 10 cols × 3 rows").
pub const MIN_PANE_COLS: u32 = 10;
/// Lowest pane in cells (`docs/09` §4).
pub const MIN_PANE_ROWS: u32 = 3;

/// A pane's place.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Frame {
    /// The session it shows.
    pub session: SessionId,
    /// Its rectangle, border included.
    pub rect: Rect,
    /// The nearest split above it of each axis (horizontal, vertical), as divider indices.
    pub splits: [Option<usize>; 2],
}

/// A divider between the two children of a split.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Divider {
    /// Its split's axis.
    pub axis: Axis,
    /// The visible line.
    pub line: Rect,
    /// The whole split.
    pub span: Rect,
    /// The least extent the first and the second child need along the axis.
    pub least: (u32, u32),
}

/// The sizes a layout is laid out with, in physical pixels.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Hash)]
pub struct Sizes {
    /// The divider line.
    pub line: u32,
    /// The smallest pane frame (width, height): 10 × 3 cells with padding and border.
    pub least: (u32, u32),
}

/// The panes and dividers of a layout.
#[derive(Debug, Default)]
pub struct Geometry {
    /// The panes shown, left to right and top to bottom.
    pub frames: Vec<Frame>,
    /// In the pre-order of the splits: divider `i` is split `i` of the tree.
    pub dividers: Vec<Divider>,
}

/// Slot of an axis in [`Frame::splits`].
pub const fn slot(axis: Axis) -> usize {
    match axis {
        Axis::Horizontal => 0,
        Axis::Vertical => 1,
    }
}

impl Geometry {
    /// Lays `layout` out over `area`; with `zoomed` shown, that pane alone fills it.
    pub fn lay_out(
        &mut self,
        layout: &Layout,
        area: Rect,
        sizes: Sizes,
        zoomed: Option<SessionId>,
    ) {
        self.frames.clear();
        self.dividers.clear();
        if let Some(session) = zoomed.filter(|z| layout.contains(ferrum_project::SessionKey(z.0))) {
            self.frames.push(Frame { session, rect: area, splits: [None; 2] });
            return;
        }
        self.place(layout, area, sizes, [None; 2]);
    }

    fn place(&mut self, node: &Layout, rect: Rect, sizes: Sizes, splits: [Option<usize>; 2]) {
        match node {
            Layout::Pane { session } => {
                self.frames.push(Frame { session: SessionId(session.0), rect, splits });
            }
            Layout::Split { axis, ratio, first, second } => {
                let index = self.dividers.len();
                let available = along(rect, *axis).saturating_sub(sizes.line);
                let share = u64::from(available) * u64::from(*ratio) / u64::from(RATIO_SCALE);
                let first_len = u32::try_from(share).unwrap_or(available);
                let (a, line, b) = cut(rect, *axis, first_len, sizes.line);
                let least = (least(first, *axis, sizes), least(second, *axis, sizes));
                self.dividers.push(Divider { axis: *axis, line, span: rect, least });
                let mut inner = splits;
                if let Some(entry) = inner.get_mut(slot(*axis)) {
                    *entry = Some(index);
                }
                self.place(first, a, sizes, inner);
                self.place(second, b, sizes, inner);
            }
        }
    }

    /// The divider whose hit area (`hit` physical pixels across the line) holds `point`.
    pub fn divider_at(&self, point: Point, hit: u32) -> Option<usize> {
        self.dividers.iter().position(|divider| point.is_in(hit_area(divider, hit)))
    }

    /// The frame holding `point`.
    pub fn frame_at(&self, point: Point) -> Option<&Frame> {
        self.frames.iter().find(|frame| point.is_in(frame.rect))
    }

    /// The frame of `session`.
    pub fn frame_of(&self, session: SessionId) -> Option<&Frame> {
        self.frames.iter().find(|frame| frame.session == session)
    }

    /// The nearest pane past `from`'s edge in `direction` that overlaps it across: the closest,
    /// then the one sharing the most of `from`'s edge.
    pub fn neighbor(&self, from: SessionId, direction: Direction) -> Option<SessionId> {
        let origin = self.frame_of(from)?.rect;
        self.frames
            .iter()
            .filter_map(|frame| Some((gap(origin, frame.rect, direction)?, frame)))
            .min_by_key(|(gap, frame)| (*gap, u32::MAX - overlap(origin, frame.rect, direction)))
            .map(|(_, frame)| frame.session)
    }
}

/// The ratio that puts divider `divider`'s line at `position` along its axis, kept so both
/// children keep their least extent; `None` when they cannot both fit.
pub fn ratio_at(divider: &Divider, position: u32, line: u32) -> Option<u16> {
    let start = start(divider.span, divider.axis);
    let available = along(divider.span, divider.axis).saturating_sub(line);
    let highest = available.checked_sub(divider.least.1)?;
    if divider.least.0 > highest || available == 0 {
        return None;
    }
    let first = position.saturating_sub(start).clamp(divider.least.0, highest);
    // Rounded to the nearest per mille, then nudged so the laid-out first child (rounded down,
    // `Geometry::place`) keeps both least extents.
    let (first, available) = (u64::from(first), u64::from(available));
    let scale = u64::from(RATIO_SCALE);
    let mut share = (first * scale + available / 2) / available;
    let laid = |share: u64| available * share / scale;
    if laid(share) < u64::from(divider.least.0) {
        share += 1;
    }
    if laid(share) > u64::from(highest) {
        share -= 1;
    }
    let ratio = u16::try_from(share).ok()?;
    Some(ratio.clamp(1, RATIO_SCALE - 1))
}

/// Where divider `divider`'s line starts along its axis.
pub fn line_start(divider: &Divider) -> u32 {
    start(divider.line, divider.axis)
}

/// Whether `rect` holds two panes of `sizes` side by side along `axis` with a divider.
pub fn fits_split(rect: Rect, axis: Axis, sizes: Sizes) -> bool {
    let least = match axis {
        Axis::Horizontal => sizes.least.0,
        Axis::Vertical => sizes.least.1,
    };
    along(rect, axis) >= least.saturating_mul(2).saturating_add(sizes.line)
}

/// The hit area of a divider: `hit` pixels centered on its line, along the whole split.
pub fn hit_area(divider: &Divider, hit: u32) -> Rect {
    let Divider { line, span, axis, .. } = *divider;
    match axis {
        Axis::Horizontal => {
            let x = line.x.saturating_sub(hit.saturating_sub(line.width) / 2);
            Rect::new(x, span.y, hit.max(line.width), span.height)
        }
        Axis::Vertical => {
            let y = line.y.saturating_sub(hit.saturating_sub(line.height) / 2);
            Rect::new(span.x, y, span.width, hit.max(line.height))
        }
    }
}

/// The least extent of `node` along `axis`: panes in a row add up, panes across take the most.
fn least(node: &Layout, axis: Axis, sizes: Sizes) -> u32 {
    match node {
        Layout::Pane { .. } => match axis {
            Axis::Horizontal => sizes.least.0,
            Axis::Vertical => sizes.least.1,
        },
        Layout::Split { axis: own, first, second, .. } => {
            let (a, b) = (least(first, axis, sizes), least(second, axis, sizes));
            if *own == axis { a.saturating_add(sizes.line).saturating_add(b) } else { a.max(b) }
        }
    }
}

fn along(rect: Rect, axis: Axis) -> u32 {
    match axis {
        Axis::Horizontal => rect.width,
        Axis::Vertical => rect.height,
    }
}

fn start(rect: Rect, axis: Axis) -> u32 {
    match axis {
        Axis::Horizontal => rect.x,
        Axis::Vertical => rect.y,
    }
}

/// `rect` cut along `axis` into a first part of `first` pixels, the line, and the rest.
fn cut(rect: Rect, axis: Axis, first_len: u32, line: u32) -> (Rect, Rect, Rect) {
    let second_len = along(rect, axis).saturating_sub(first_len).saturating_sub(line);
    match axis {
        Axis::Horizontal => {
            let line_x = rect.x.saturating_add(first_len);
            (
                Rect { width: first_len, ..rect },
                Rect { x: line_x, width: line, ..rect },
                Rect { x: line_x.saturating_add(line), width: second_len, ..rect },
            )
        }
        Axis::Vertical => {
            let line_y = rect.y.saturating_add(first_len);
            (
                Rect { height: first_len, ..rect },
                Rect { y: line_y, height: line, ..rect },
                Rect { y: line_y.saturating_add(line), height: second_len, ..rect },
            )
        }
    }
}

/// How far past `from`'s edge in `direction` the pane `to` starts, when it overlaps `from`
/// across; `None` when it is not that way.
fn gap(from: Rect, to: Rect, direction: Direction) -> Option<u32> {
    if overlap(from, to, direction) == 0 {
        return None;
    }
    match direction {
        Direction::Left => from.x.checked_sub(to.right()),
        Direction::Right => to.x.checked_sub(from.right()),
        Direction::Up => from.y.checked_sub(to.bottom()),
        Direction::Down => to.y.checked_sub(from.bottom()),
    }
}

/// How much of `from`'s extent across `direction` `to` shares.
fn overlap(from: Rect, to: Rect, direction: Direction) -> u32 {
    let (a, b, c, d) = match direction {
        Direction::Left | Direction::Right => (from.y, from.bottom(), to.y, to.bottom()),
        Direction::Up | Direction::Down => (from.x, from.right(), to.x, to.right()),
    };
    b.min(d).saturating_sub(a.max(c))
}

#[cfg(test)]
mod tests;
