//! The link under the pointer (`FR-TERM-016`, `docs/09` §5, `docs/10` §3 item 6): an OSC 8
//! hyperlink of the cell, else a URL or `path:line[:col]` written there. Its target is shown in
//! the status bar; while Ctrl (Cmd on macOS) is held it is underlined, and a Ctrl/Cmd+click opens
//! it (`ferrum-app` checks the scheme).

use super::TerminalView;
use crate::geometry::Point;
use crate::terminal::links::{self, Found, Link, Place, WrappedRows as _};
use crate::terminal::viewport::ViewportCache;

/// Whether the link modifier (Ctrl, Cmd on macOS) is held.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum LinkModifier {
    /// Held: the hovered link is underlined and a click opens it.
    Held,
    /// Not held.
    #[default]
    Up,
}

impl TerminalView {
    /// The pointer moved to `point` with no button held; `true` when the hovered link changed
    /// (the status bar and, with the key held, the underline change). Along one link it is compared
    /// in place, with no allocation.
    pub fn hover(&mut self, point: Point) -> bool {
        let cell = self.cell_at(point);
        if cell.is_some() && cell == self.hover_cell {
            return false; // the same cell: the same link
        }
        self.hover_cell = cell;
        if cell.is_some_and(|cell| self.hover_is_still(cell)) {
            return false;
        }
        let found = cell.and_then(|cell| self.link_at_cell(cell));
        self.set_hovered(found)
    }

    /// After output (B-4) or a scroll: the link at the hovered cell again. While it is the same
    /// link it is kept as it is, compared in place (no allocation), so its status-bar target and
    /// underline stay; `true` when it changed.
    pub(super) fn look_again(&mut self) -> bool {
        let Some(cell) = self.hover_cell else { return false };
        if self.hover_is_still(cell) {
            return false;
        }
        let found = self.link_at_cell(cell);
        self.set_hovered(found)
    }

    /// Sets the hovered link; `true` when it changed.
    fn set_hovered(&mut self, found: Option<Found>) -> bool {
        let changed = found != self.hovered;
        if changed {
            self.hover_target.clear();
            if let Some(found) = &found {
                self.hover_target.push_str(&found.link.target());
            }
        }
        self.hovered = found;
        changed
    }

    /// Whether the hovered link is still the one at `(col, row)`.
    fn hover_is_still(&mut self, (col, row): (u16, u16)) -> bool {
        let (Some(cache), Some(found)) = (self.cache.as_ref(), self.hovered.as_ref()) else {
            return false;
        };
        match set_link(cache, (row, col)) {
            Some((uri, start, end)) => {
                matches!(&found.link, Link::Url(url) if url == uri)
                    && (start, end) == (found.start, found.end)
            }
            None => links::still(found, cache, (row, col), &mut self.link_scratch),
        }
    }

    /// The pointer left the pane; `true` when a link was hovered.
    pub fn unhover(&mut self) -> bool {
        self.hover_cell = None;
        self.hovered.take().is_some()
    }

    /// The link at `point` (a Ctrl/Cmd+click).
    pub fn link_under(&mut self, point: Point) -> Option<Link> {
        self.link_at_cell(self.cell_at(point)?).map(|found| found.link)
    }

    /// The link the pointer is on.
    pub fn hovered_link(&self) -> Option<&Link> {
        self.hovered.as_ref().map(|found| &found.link)
    }

    /// What the status bar shows for the link the pointer is on (`docs/10` §3 item 6).
    pub fn hovered_target(&self) -> Option<&str> {
        self.hovered.as_ref().map(|_| self.hover_target.as_str())
    }

    /// The characters that cut a link out of the text (`terminal.link_characters`).
    pub fn set_link_characters(&mut self, chars: ferrum_config::LinkCharacters) {
        self.link_scratch.chars = chars;
    }

    /// The link modifier went down or up; `true` when the underline changed.
    pub fn set_link_modifier(&mut self, key: LinkModifier) -> bool {
        let changed = key != self.link_modifier && self.hovered.is_some();
        self.link_modifier = key;
        changed
    }

    /// The link at `(col, row)`.
    fn link_at_cell(&mut self, (col, row): (u16, u16)) -> Option<Found> {
        let cache = self.cache.as_ref()?;
        if let Some((uri, start, end)) = set_link(cache, (row, col)) {
            return Some(Found { link: Link::Url(uri.to_owned()), start, end });
        }
        links::detect(cache, (row, col), &mut self.link_scratch)
    }

    /// The first and last cells to underline: the link picked by keyboard, else the
    /// hovered one while the key is held.
    pub(super) fn underlined(&self) -> Option<(Place, Place)> {
        let hovered = || self.hovered.as_ref().filter(|_| self.link_modifier == LinkModifier::Held);
        let found = self.picked.as_ref().or_else(hovered)?;
        Some((found.start, found.end))
    }
}

/// The OSC 8 hyperlink at a cell: its URI, first and last cells, over the soft-wrapped rows it goes
/// on in.
pub(super) fn set_link(cache: &ViewportCache, (row, col): Place) -> Option<(&str, Place, Place)> {
    let (uri, first, last) = cache.link(row, col)?;
    let last_col = cache.size().cols.saturating_sub(1);
    let same = |row, col| cache.link(row, col).filter(|(other, ..)| *other == uri);
    let (mut start, mut end) = ((row, first), (row, last));
    while start.1 == 0
        && let Some(above) = start.0.checked_sub(1).filter(|&above| cache.is_wrapped(above))
        && let Some((_, first, _)) = same(above, last_col)
    {
        start = (above, first);
    }
    while end.1 == last_col
        && cache.is_wrapped(end.0)
        && let Some((_, _, last)) = same(end.0.saturating_add(1), 0)
    {
        end = (end.0.saturating_add(1), last);
    }
    Some((uri, start, end))
}
