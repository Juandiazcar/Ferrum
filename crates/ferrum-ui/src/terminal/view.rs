//! The terminal view widget: one pane showing the attached session's viewport cache.
//!
//! It turns the pane rectangle into a cell grid (padding from the settings, `docs/09` §5),
//! encodes keys, mouse and focus for the program per its modes, scrolls the history with the
//! wheel, shows the IME composition at the cursor (`FR-UI-016`), and paints through the
//! process's [`Glyphs`] with a [`Painter`] that repaints only changed rows.

use ferrum_proto::{DaemonMessage, ProtoError, SessionId, Snapshot, Viewport};
use ferrum_render::font::CellMetrics;
use ferrum_render::{Cell, Frame, Glyphs, Grid, Overlay, Painter, Rect, Target};

use self::cursor::BlinkPhase;
use self::scroll::HistoryReplies;
use super::colors::Resolver;
use super::link_rows::LinkRows;
use super::links::{self, Found};
use super::preedit::PreeditRows;
use super::viewport::{FrameState, ViewportCache, WindowHeader};
use crate::action::Action;
use crate::geometry::{Point, inset};
use crate::input::Modifiers;
use crate::input::{
    Focus, KeyEvent, KittyKeyboard, MouseAction, MouseButton, MouseEvent, encode_focus, encode_key,
    encode_mouse,
};

/// Whether the window has keyboard focus (unfocused: hollow cursor, `FR-TERM-017`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum WindowFocus {
    /// Focused.
    Focused,
    /// Not focused.
    Unfocused,
}

/// What a daemon message did to the view.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Update {
    /// Not this view's session, or nothing to paint yet.
    None,
    /// Paint a frame.
    Redraw,
    /// Ask for a fresh snapshot (attach again).
    Reattach,
    /// Send the scroll position again (`Scroll`): the history moved.
    Rescroll(u32),
}

/// The terminal pane.
#[derive(Debug)]
pub struct TerminalView {
    history: HistoryReplies,
    cache: Option<ViewportCache>,
    resolver: Resolver,
    painter: Painter,
    pane: Rect,
    metrics: Option<CellMetrics>,
    padding: (u32, u32),
    focus: WindowFocus,
    preedit: String,
    /// Cells of the cursor row with the composition written over them.
    preedit_row: Vec<Cell>,
    /// The cell the pointer is on and the button held, for motion reports.
    pointer: Option<(u16, u16)>,
    held: Option<MouseButton>,
    kitty: KittyKeyboard,
    scratch: Vec<u8>,
    /// Whether a blinking cursor is in its shown or hidden half.
    blink: BlinkPhase,
    /// The selection shown and the mouse gesture making one.
    select: select::Selecting,
    /// The link under the pointer, and the cell it was looked for at.
    hovered: Option<Found>,
    hover_cell: Option<(u16, u16)>,
    /// The hovered link's target, as the status bar shows it.
    hover_target: String,
    /// The link picked by keyboard (*Open link*), and its target.
    picked: Option<Found>,
    picked_target: String,
    link_scratch: links::Scratch,
    /// Whether Ctrl/Cmd is held (the hovered link is underlined).
    link_modifier: LinkModifier,
    /// Cells of the underlined link's rows.
    link_rows: Vec<Cell>,
}

impl TerminalView {
    /// An empty view with the colors of `resolver`.
    pub fn new(resolver: Resolver, kitty: KittyKeyboard) -> Self {
        Self {
            history: HistoryReplies::Window,
            cache: None,
            resolver,
            painter: Painter::new(),
            pane: Rect::default(),
            metrics: None,
            padding: (0, 0),
            focus: WindowFocus::Focused,
            preedit: String::new(),
            preedit_row: Vec::new(),
            pointer: None,
            held: None,
            kitty,
            scratch: Vec::new(),
            blink: BlinkPhase::Shown,
            select: select::Selecting::default(),
            hovered: None,
            hover_cell: None,
            hover_target: String::new(),
            picked: None,
            picked_target: String::new(),
            link_scratch: links::Scratch::default(),
            link_modifier: LinkModifier::Up,
            link_rows: Vec::new(),
        }
    }

    /// The session shown, if any.
    pub fn session(&self) -> Option<SessionId> {
        self.cache.as_ref().map(ViewportCache::session)
    }

    /// The pane rectangle.
    pub fn pane(&self) -> Rect {
        self.pane
    }

    /// The grid size the pane holds with `metrics`, at least 1×1.
    pub fn grid_size(&self) -> Option<Viewport> {
        let metrics = self.metrics?;
        let area = inset(self.pane, self.padding.0, self.padding.1);
        let cols = (area.width / metrics.width.max(1)).clamp(1, u32::from(u16::MAX));
        let rows = (area.height / metrics.height.max(1)).clamp(1, u32::from(u16::MAX));
        Some(Viewport { cols: u16::try_from(cols).ok()?, rows: u16::try_from(rows).ok()? })
    }

    /// Sets the pane, cell metrics and padding (physical pixels); returns the new grid size
    /// when it differs from the attached session's.
    pub fn set_layout(
        &mut self,
        pane: Rect,
        metrics: CellMetrics,
        padding: (u32, u32),
    ) -> Option<Action> {
        (self.pane, self.metrics, self.padding) = (pane, Some(metrics), padding);
        let size = self.grid_size()?;
        let cache = self.cache.as_ref()?;
        (cache.size() != size)
            .then(|| Action::ResizeSession { session: cache.session(), viewport: size })
    }

    /// Sets the window focus; returns the focus report for the program, if it asked for one.
    pub fn set_focus(&mut self, focus: WindowFocus) -> Option<Action> {
        self.focus = focus;
        self.picked = None;
        let cache = self.cache.as_ref()?;
        self.scratch.clear();
        let report = match focus {
            WindowFocus::Focused => Focus::Gained,
            WindowFocus::Unfocused => Focus::Lost,
        };
        encode_focus(report, cache.modes(), &mut self.scratch);
        self.input_action()
    }

    /// Detaches from the session shown.
    pub fn clear(&mut self) {
        (self.hovered, self.hover_cell, self.picked) = (None, None, None);
        self.cache = None;
        self.painter = Painter::new();
        self.select = select::Selecting::default();
    }

    /// Applies a daemon message for this view's session (or a snapshot that attaches it).
    ///
    /// # Errors
    /// [`ProtoError`] for a malformed row.
    pub fn apply(&mut self, message: &DaemonMessage) -> Result<Update, ProtoError> {
        if let DaemonMessage::Selection { session_id, span } = message {
            if self.session() != Some(*session_id) {
                return Ok(Update::None);
            }
            self.select.span = *span;
            return Ok(Update::Redraw);
        }
        let state = self.apply_rows(message)?;
        self.number_lines(message);
        let update = match state {
            None | Some(FrameState::Partial) => return Ok(Update::None),
            Some(FrameState::Complete) => Update::Redraw,
            Some(FrameState::Stale) => Update::Reattach,
            Some(FrameState::Refetch) => {
                Update::Rescroll(self.cache.as_ref().map_or(0, ViewportCache::offset))
            }
        };
        // The rows may have changed under the pointer: its link is looked for again, and kept
        // while it is the same (`docs/10` §3 item 6: shown on hover). Not before the frame is
        // whole: a changed link repaints with it.
        let _changed = self.look_again();
        Ok(update)
    }

    /// Applies a message with rows to the cache; `None` when it is not for this view.
    fn apply_rows(&mut self, message: &DaemonMessage) -> Result<Option<FrameState>, ProtoError> {
        if let DaemonMessage::Snapshot(snapshot) = message {
            return self.apply_snapshot(snapshot).map(Some);
        }
        let Some(cache) = self.cache.as_mut() else { return Ok(None) };
        let session = cache.session();
        let state = match message {
            DaemonMessage::Damage(damage) if damage.session_id == session => {
                cache.apply_damage(damage, &mut self.resolver)?
            }
            DaemonMessage::Rows { session_id, region, rows } if *session_id == session => {
                cache.apply_rows(*region, rows, &self.resolver)?
            }
            DaemonMessage::HistoryWindow { session_id, start, total, rows, has_more }
                if *session_id == session =>
            {
                let header = WindowHeader { start: *start, total: *total, has_more: *has_more };
                cache.apply_window(header, rows, &self.resolver)?
            }
            _ => return Ok(None),
        };
        if changes_rows(message) {
            self.picked = None;
        }
        Ok(Some(state))
    }

    /// A snapshot replaces the rows, and the session shown when it is another's. The daemon's
    /// view behind it is new or resized, with no selection: the highlight ends (it says so only
    /// for a selection it had sent).
    fn apply_snapshot(&mut self, snapshot: &Snapshot) -> Result<FrameState, ProtoError> {
        (self.select.span, self.picked) = (None, None);
        if let Some(cache) = self.cache.as_mut().filter(|c| c.session() == snapshot.session_id) {
            return cache.apply_snapshot(snapshot, &mut self.resolver);
        }
        self.select.end(); // another session's gesture
        let cache = ViewportCache::from_snapshot(snapshot, &mut self.resolver)?;
        let partial = cache.is_partial();
        self.cache = Some(cache);
        Ok(if partial { FrameState::Partial } else { FrameState::Complete })
    }

    /// Encodes a key for the program (after the keymap found no command): an input action,
    /// plus a scroll back to the live screen when the view was scrolled.
    pub fn key(&mut self, event: &KeyEvent<'_>, out: &mut Vec<Action>) {
        let Some(cache) = self.cache.as_mut() else { return };
        self.scratch.clear();
        encode_key(event, cache.modes(), self.kitty, &mut self.scratch);
        if self.scratch.is_empty() {
            return;
        }
        if cache.offset() > 0 {
            if let Err(error) = cache.scroll_by(i64::MIN, &self.resolver) {
                // The rows are this cache's own encoding; a failure leaves that row incomplete.
                tracing::warn!(%error, "a screen row did not decode");
            }
            out.push(Action::Scroll { session: cache.session(), offset: 0 });
        }
        self.blink = BlinkPhase::Shown;
        out.extend(self.input_action());
    }

    /// The IME composition changed (`FR-UI-016`); an empty text ends it.
    pub fn set_preedit(&mut self, text: &str) {
        self.preedit.clear();
        self.preedit.push_str(text);
    }

    /// The IME committed text: it is typed into the program.
    pub fn commit(&mut self, text: &str) -> Option<Action> {
        self.preedit.clear();
        self.cache.as_ref()?;
        self.scratch.clear();
        self.scratch.extend_from_slice(text.as_bytes());
        self.input_action()
    }

    /// Where the input method should place its window: the cursor cell.
    pub fn ime_area(&self) -> Option<Rect> {
        let cursor = self.cache.as_ref()?.cursor()?;
        Some(self.grid()?.cell(cursor.col, cursor.row))
    }

    /// A mouse event at `point` (physical pixels of the window): a report when the program
    /// tracks the mouse.
    pub fn mouse(
        &mut self,
        action: MouseAction,
        point: Point,
        modifiers: Modifiers,
        out: &mut Vec<Action>,
    ) {
        let Some((col, row)) = self.cell_at(point) else { return };
        let action = match action {
            MouseAction::Motion(_) if self.pointer == Some((col, row)) => return,
            MouseAction::Motion(_) => MouseAction::Motion(self.held),
            MouseAction::Press(button) if !button.is_wheel() => {
                self.held = Some(button);
                action
            }
            MouseAction::Release(_) => {
                self.held = None;
                action
            }
            MouseAction::Press(_) => action,
        };
        self.pointer = Some((col, row));
        let Some(cache) = self.cache.as_ref() else { return };
        self.scratch.clear();
        let event = MouseEvent { action, col, row, modifiers };
        if encode_mouse(&event, cache.modes(), &mut self.scratch) {
            out.extend(self.input_action());
        }
    }

    fn input_action(&self) -> Option<Action> {
        let session = self.session()?;
        (!self.scratch.is_empty()).then(|| Action::Input { session, bytes: self.scratch.clone() })
    }

    fn grid(&self) -> Option<Grid> {
        let metrics = self.metrics?;
        let size = self.cache.as_ref().map_or(self.grid_size()?, ViewportCache::size);
        let area = inset(self.pane, self.padding.0, self.padding.1);
        Some(Grid {
            pane: self.pane,
            x: area.x,
            y: area.y,
            cols: size.cols,
            rows: size.rows,
            metrics,
            background: self.resolver.background(),
        })
    }

    /// The cell under `point`, clamped to the grid.
    fn cell_at(&self, point: Point) -> Option<(u16, u16)> {
        let grid = self.grid()?;
        if !point.is_in(self.pane) {
            return None;
        }
        let col = point.x.saturating_sub(grid.x) / grid.metrics.width.max(1);
        let row = point.y.saturating_sub(grid.y) / grid.metrics.height.max(1);
        let col = u16::try_from(col).unwrap_or(u16::MAX).min(grid.cols.saturating_sub(1));
        let row = u16::try_from(row).unwrap_or(u16::MAX).min(grid.rows.saturating_sub(1));
        Some((col, row))
    }

    /// Paints the pane into `target` and returns the damaged rectangles. `buffer_age` is the
    /// window buffer's age (0: unknown contents).
    pub fn paint<'p>(
        &'p mut self,
        glyphs: &mut Glyphs,
        target: &mut Target<'_>,
        buffer_age: u8,
    ) -> &'p [Rect] {
        let Some(grid) = self.grid() else { return &[] };
        let Some(cache) = self.cache.as_ref() else {
            target.fill(self.pane, self.resolver.background());
            self.painter = Painter::new();
            return std::slice::from_ref(&self.pane);
        };
        let overlay = Overlay { cursor: self.cursor(cache), selection: self.painted_selection() };
        let underlined = self.underlined();
        let rows = PreeditRows::new(cache, &self.preedit, &mut self.preedit_row);
        let rows = LinkRows::new(&rows, underlined, &mut self.link_rows);
        let frame = Frame { grid, rows: &rows, overlay, buffer_age };
        self.painter.paint(glyphs, target, &frame)
    }
}

/// Whether `message` may change the rows shown: not a frame that only moves the cursor.
fn changes_rows(message: &DaemonMessage) -> bool {
    !matches!(message, DaemonMessage::Damage(d) if d.rows.is_empty() && d.scroll_delta == 0)
}

/// The cell rectangle of `grid` at (`col`, `row`).
trait CellRect {
    fn cell(&self, col: u16, row: u16) -> Rect;
}

impl CellRect for Grid {
    fn cell(&self, col: u16, row: u16) -> Rect {
        let (width, height) = (self.metrics.width, self.metrics.height);
        Rect::new(
            self.x.saturating_add(u32::from(col).saturating_mul(width)),
            self.y.saturating_add(u32::from(row).saturating_mul(height)),
            width,
            height,
        )
    }
}

mod cursor;
mod hover;
mod pick;
mod scroll;
mod select;

pub use hover::LinkModifier;
pub use select::Edge;
#[cfg(test)]
mod hover_tests;
#[cfg(test)]
mod select_tests;
#[cfg(test)]
mod tests;
