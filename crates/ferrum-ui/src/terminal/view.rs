//! The terminal view widget: one pane showing the attached session's viewport cache.
//!
//! It turns the pane rectangle into a cell grid (padding from the settings, `docs/09` §5),
//! encodes keys, mouse and focus for the program per its modes, scrolls the history with the
//! wheel, shows the IME composition at the cursor (`FR-UI-016`), and paints through the
//! process's [`Glyphs`] with a [`Painter`] that repaints only changed rows.

use ferrum_config::Chrome;
use ferrum_proto::{DaemonMessage, ProtoError, SessionId, Snapshot, Viewport};
use ferrum_render::font::CellMetrics;
use ferrum_render::{Cell, Painter, Rect};

use self::cursor::BlinkPhase;
use self::paint::CellRect as _;
use self::scroll::HistoryReplies;
use super::colors::Resolver;
use super::images::Images;
use super::links::{self, Found};
use super::viewport::{FrameState, ViewportCache, WindowHeader};
use crate::action::Action;
use crate::geometry::{Point, inset};
use crate::input::Modifiers;
use crate::input::{
    Focus, KeyEvent, KittyKeyboard, MouseAction, MouseButton, MouseEvent, encode_focus, encode_key,
    encode_mouse,
};
use crate::widgets::RegionHistory;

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
    /// The frames painted while no rows came yet.
    blank: RegionHistory,
    pane: Rect,
    metrics: Option<CellMetrics>,
    padding: (u32, u32),
    focus: WindowFocus,
    pub(crate) preedit: String,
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
    /// The search matches shown.
    find: find::Finder,
    /// Prompt navigation.
    asking: prompts::Asking,
    scrollbar: scrollbar::Scrollbar,
    pub(crate) images: Images,
    /// View rows the search bar covers.
    covered_rows: u16,
    /// The size of the pane that the daemon was told last, or that the session had.
    told: Option<Viewport>,
    /// The chrome's sizes and tints.
    chrome: Chrome,
}

impl TerminalView {
    /// An empty view with the colors of `resolver`.
    pub fn new(resolver: Resolver, kitty: KittyKeyboard) -> Self {
        Self {
            history: HistoryReplies::Window,
            cache: None,
            resolver,
            painter: Painter::new(),
            blank: RegionHistory::default(),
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
            find: find::Finder::default(),
            asking: prompts::Asking::default(),
            scrollbar: scrollbar::Scrollbar::default(),
            images: Images::default(),
            covered_rows: 0,
            told: None,
            chrome: Chrome::default(),
        }
    }

    /// Draws its marks with `chrome` (`appearance.chrome`).
    pub(crate) fn set_chrome(&mut self, chrome: Chrome) {
        self.chrome = chrome;
    }

    /// Encodes keys with `kitty` allowed or not (`terminal.kitty_keyboard`).
    pub(crate) fn set_kitty(&mut self, kitty: KittyKeyboard) {
        self.kitty = kitty;
    }

    /// Resolves colors with `resolver` from now on: the cells shown keep theirs until the session
    /// is attached again.
    pub(crate) fn set_resolver(&mut self, resolver: Resolver) {
        self.resolver = resolver;
    }

    /// The session shown, if any.
    pub fn session(&self) -> Option<SessionId> {
        self.cache.as_ref().map(ViewportCache::session)
    }

    /// How many lines above the live screen the view is (0: live).
    pub fn offset(&self) -> u32 {
        self.cache.as_ref().map_or(0, ViewportCache::offset)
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
    /// when it differs from the attached session's. Once for each size: the session can have
    /// that of another Ferrum's window, and two that insist would resize it in turns for ever.
    pub fn set_layout(
        &mut self,
        pane: Rect,
        metrics: CellMetrics,
        padding: (u32, u32),
    ) -> Option<Action> {
        (self.pane, self.metrics, self.padding) = (pane, Some(metrics), padding);
        let size = self.grid_size()?;
        let cache = self.cache.as_ref()?;
        let before = self.told.replace(size);
        // A size that changed is told also when the session seems to have it: an answer may be due.
        (before != Some(size) && (before.is_some() || cache.size() != size))
            .then(|| Action::ResizeSession { session: cache.session(), viewport: size })
    }

    /// The daemon was told `size` with the attachment.
    pub(crate) fn attached_at(&mut self, size: Viewport) {
        self.told = Some(size);
    }

    /// Whether `size` is the last one the daemon was told.
    pub(crate) fn has_told(&self, size: Viewport) -> bool {
        self.told == Some(size)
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
        (self.cache, self.images) = (None, Images::default());
        self.painter = Painter::new();
        self.select = select::Selecting::default();
        self.find = find::Finder::default();
        self.forget_prompts();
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
        self.note_history(message);
        Ok(Some(state))
    }

    /// A snapshot replaces the rows, and the session shown when it is another's. The daemon's
    /// view behind it is new or resized, with no selection: the highlight ends (it says so only
    /// for a selection it had sent).
    fn apply_snapshot(&mut self, snapshot: &Snapshot) -> Result<FrameState, ProtoError> {
        (self.select.span, self.picked) = (None, None);
        self.forget_prompts();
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
        self.back_to_live(out);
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
}

/// Whether `message` may change the rows shown: not a frame that only moves the cursor.
pub(crate) fn changes_rows(message: &DaemonMessage) -> bool {
    !matches!(message, DaemonMessage::Damage(d) if d.rows.is_empty() && d.scroll_delta == 0)
}

mod cursor;
pub(crate) mod find;
mod hover;
mod paint;
mod pick;
pub(crate) mod prompts;
mod scroll;
pub(crate) mod scrollbar;
mod select;

pub use hover::LinkModifier;
pub use paint::Held;
pub use select::Edge;
#[cfg(test)]
mod hover_tests;
#[cfg(test)]
mod select_tests;
#[cfg(test)]
mod tests;
