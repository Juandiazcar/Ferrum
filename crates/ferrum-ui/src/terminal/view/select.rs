//! Selecting with the mouse (`FR-TERM-014`): a click and drag selects along the text, a
//! double-click a word, a triple-click a line, Alt+drag a rectangle, Shift+click extends the
//! selection; dragging past the top or bottom of the pane scrolls the history one line per
//! auto-scroll step (`terminal.auto_scroll_ms`), only while the drag lasts.
//!
//! The daemon holds the selection (protocol 1.4): the view sends where the mouse is
//! (`Action::Select`) and paints the cells the daemon sends back (`DaemonMessage::Selection`),
//! in the frame's line coordinates (line 0 is the top screen row, negative lines are history).
//! What it sends names the lines by their stable numbers, counted from the number of the top row
//! of the frame it shows (`DaemonMessage::ScreenTop`), so a click means the text under it
//! whatever the program printed since. A daemon before 1.4 sends no number: nothing is sent to it.

use std::time::{Duration, Instant};

use ferrum_proto::{
    DaemonMessage, Point as Cell, SelectAction, SelectionKind, SelectionShape, SelectionSpan,
    SessionId, StablePoint,
};
use ferrum_render::{Selection as Painted, SelectionKind as PaintedKind};

use super::TerminalView;
use crate::action::Action;
use crate::geometry::Point;
use crate::input::{self, Modifiers};

/// Clicks after which the count starts over (single, double, triple).
const MAX_CLICKS: u8 = 3;

/// Which edge of the pane a drag went past, for auto-scroll.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Edge {
    /// Above the first row: toward the history.
    Top,
    /// Below the last row: toward the live screen.
    Bottom,
}

/// The selection gesture under way and the last clicks.
#[derive(Debug, Default)]
pub(super) struct Selecting {
    /// The cells to paint, as the daemon last sent them.
    pub(super) span: Option<SelectionSpan>,
    /// The drag in progress: the cell last sent and whether the pointer moved off the press.
    drag: Option<Drag>,
    /// The last press: when, where, and how many quick clicks it ended.
    last_click: Option<(Instant, Cell, u8)>,
    /// The numbering and the line number of the top row of the frame shown.
    pub(super) top: Option<(u32, u64)>,
    /// The same of `SessionId`'s next frame: it takes effect with that frame.
    next_top: Option<(SessionId, (u32, u64))>,
}

impl Selecting {
    /// Forgets the selection of the session shown before; what was announced is kept.
    pub(super) fn end(&mut self) {
        *self = Self { next_top: self.next_top, ..Self::default() };
    }
}

#[derive(Debug, Clone, Copy)]
struct Drag {
    at: Cell,
    moved: bool,
    edge: Option<Edge>,
}

impl TerminalView {
    /// Whether mouse events go to the program: it tracks the mouse and Shift is not held
    /// (Shift selects in a program that tracks the mouse, as in xterm).
    pub fn reports_mouse(&self, modifiers: Modifiers) -> bool {
        let Some(cache) = self.cache.as_ref() else { return false };
        input::mouse_tracking(cache.modes().modes).is_some()
            && !modifiers.contains(Modifiers::SHIFT)
    }

    /// Whether the daemon shows a selection in this pane.
    pub fn has_selection(&self) -> bool {
        self.select.span.is_some()
    }

    /// The left button went down at `point` at `at`: a selection starts (by cells, words or
    /// lines after one, two or three quick clicks on the same cell; a rectangle with Alt), or
    /// with Shift the selection extends to it. `double_click` is the quick-click interval.
    pub fn select_press(
        &mut self,
        (point, at): (Point, Instant),
        modifiers: Modifiers,
        double_click: Duration,
        out: &mut Vec<Action>,
    ) {
        let Some((cell, _)) = self.cell_clamped(point) else { return };
        if modifiers.contains(Modifiers::SHIFT) && self.has_selection() {
            self.select.drag = Some(Drag { at: cell, moved: true, edge: None });
            return self.send_extend(cell, out);
        }
        let count = match self.select.last_click {
            Some((then, last, count))
                if last == cell && at.saturating_duration_since(then) <= double_click =>
            {
                count % MAX_CLICKS + 1
            }
            _ => 1,
        };
        self.select.last_click = Some((at, cell, count));
        let kind = match count {
            2 => SelectionKind::Word,
            3 => SelectionKind::Line,
            _ if modifiers.contains(Modifiers::ALT) => SelectionKind::Block,
            _ => SelectionKind::Simple,
        };
        self.select.drag = Some(Drag { at: cell, moved: count > 1, edge: None });
        if let Some(point) = self.stable(cell) {
            self.send_select(SelectAction::Start { point, kind }, out);
        }
    }

    /// The pointer moved with the left button held: the selection extends to the cell under it
    /// (clamped to the pane). Returns the edge it is past, if any: the window then steps
    /// auto-scroll ([`auto_scroll`](Self::auto_scroll)).
    pub fn select_drag(&mut self, point: Point, out: &mut Vec<Action>) -> Option<Edge> {
        let (cell, edge) = self.cell_clamped(point)?;
        let drag = self.select.drag.as_mut()?;
        drag.edge = edge;
        if drag.at != cell {
            (drag.at, drag.moved) = (cell, true);
            self.send_extend(cell, out);
        }
        edge
    }

    /// One auto-scroll step of a drag past an edge: the history moves one line that way and the
    /// selection follows to the row at that edge. Returns the edge when the drag is still past
    /// it, so the window asks for the next step; `None` when nothing moved (an end of the
    /// history, the alternate screen), so no wake-up is left (`AC-PERF-06`): the pointer's next
    /// move past the edge tries again.
    pub fn auto_scroll(&mut self, out: &mut Vec<Action>) -> Option<Edge> {
        let edge = self.select.drag?.edge?;
        let cache = self.cache.as_ref()?;
        let (rows, before) = (cache.size().rows, cache.offset());
        let (lines, row) = match edge {
            Edge::Top => (1, 0),
            Edge::Bottom => (-1, rows.saturating_sub(1)),
        };
        self.scroll_history(lines, out);
        if self.cache.as_ref()?.offset() == before {
            return None;
        }
        let col = self.select.drag?.at.col;
        let cell = self.line_cell(col, row)?;
        if let Some(drag) = self.select.drag.as_mut() {
            drag.at = cell;
        }
        self.send_extend(cell, out);
        Some(edge)
    }

    /// The left button went up: `true` when a selection was made (the pointer moved, or a
    /// double- or triple-click); a plain click clears the selection.
    pub fn select_release(&mut self, out: &mut Vec<Action>) -> bool {
        let Some(drag) = self.select.drag.take() else { return false };
        if !drag.moved {
            self.send_select(SelectAction::Clear, out);
        }
        drag.moved
    }

    /// Ends the selection (after a smart copy, `docs/09` §5).
    pub fn clear_selection(&mut self, out: &mut Vec<Action>) {
        if self.has_selection() {
            self.send_select(SelectAction::Clear, out);
        }
    }

    /// Whether a selection drag is under way.
    pub fn is_selecting(&self) -> bool {
        self.select.drag.is_some()
    }

    /// Keeps the number of a session's top row and uses it from the first message of the frame it
    /// belongs to on: the scroll offset changes with that message too.
    pub(super) fn number_lines(&mut self, message: &DaemonMessage) {
        let framed = match message {
            DaemonMessage::ScreenTop { session_id, numbering, line } => {
                self.select.next_top = Some((*session_id, (*numbering, *line)));
                return;
            }
            DaemonMessage::Snapshot(snapshot) => snapshot.session_id,
            DaemonMessage::Damage(damage) => damage.session_id,
            _ => return,
        };
        if self.session() == Some(framed)
            && let Some((_, top)) = self.select.next_top.take_if(|(of, _)| *of == framed)
        {
            self.select.top = Some(top);
        }
    }

    /// `cell` by its stable line number; `None` before the daemon told it.
    fn stable(&self, cell: Cell) -> Option<StablePoint> {
        let (numbering, top) = self.select.top?;
        let line = top.saturating_add_signed(i64::from(cell.line));
        Some(StablePoint { numbering, line, col: cell.col })
    }

    fn send_extend(&self, cell: Cell, out: &mut Vec<Action>) {
        if let Some(point) = self.stable(cell) {
            self.send_select(SelectAction::Extend(point), out);
        }
    }

    fn send_select(&self, action: SelectAction, out: &mut Vec<Action>) {
        if let Some(session) = self.session().filter(|_| self.select.top.is_some()) {
            out.push(Action::Select { session, action });
        }
    }

    /// The cell under `point` in line coordinates, clamped to the grid, and the edge it is
    /// past vertically.
    fn cell_clamped(&self, point: Point) -> Option<(Cell, Option<Edge>)> {
        let grid = self.grid()?;
        let (width, height) = (grid.metrics.width.max(1), grid.metrics.height.max(1));
        let bottom = grid.y.saturating_add(u32::from(grid.rows).saturating_mul(height));
        let edge = if point.y < grid.y {
            Some(Edge::Top)
        } else if point.y >= bottom {
            Some(Edge::Bottom)
        } else {
            None
        };
        let col = point.x.saturating_sub(grid.x) / width;
        let row = point.y.saturating_sub(grid.y) / height;
        let col = u16::try_from(col).unwrap_or(u16::MAX).min(grid.cols.saturating_sub(1));
        let row = u16::try_from(row).unwrap_or(u16::MAX).min(grid.rows.saturating_sub(1));
        Some((self.line_cell(col, row)?, edge))
    }

    /// View row `row` at column `col` in line coordinates (the scroll offset taken out).
    fn line_cell(&self, col: u16, row: u16) -> Option<Cell> {
        let offset = i64::from(self.cache.as_ref()?.offset());
        let line = i32::try_from(i64::from(row) - offset).unwrap_or(i32::MIN);
        Some(Cell { line, col })
    }

    /// The selection as the painter draws it: its cells on the rows in view, in view rows.
    pub(super) fn painted_selection(&self) -> Option<Painted> {
        let span = self.select.span?;
        let cache = self.cache.as_ref()?;
        let size = cache.size();
        let offset = i64::from(cache.offset());
        let last_row = i64::from(size.rows) - 1;
        let (start, end) = (i64::from(span.start.line) + offset, i64::from(span.end.line) + offset);
        if end < 0 || start > last_row {
            return None;
        }
        let last_col = size.cols.saturating_sub(1);
        let block = span.shape == SelectionShape::Block;
        let clip = |row: i64, col: u16, before: u16| {
            let clamped = u16::try_from(row.clamp(0, last_row)).unwrap_or(0);
            let col = if row == i64::from(clamped) || block { col } else { before };
            (col.min(last_col), clamped)
        };
        let colors = self.resolver.colors();
        Some(Painted {
            start: clip(start, span.start.col, 0),
            end: clip(end, span.end.col, last_col),
            kind: if block { PaintedKind::Block } else { PaintedKind::Linear },
            bg: colors.selection_bg,
            fg: Some(colors.selection_fg),
        })
    }
}
