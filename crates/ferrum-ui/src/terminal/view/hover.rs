//! The link under the pointer (`FR-TERM-016`, `docs/09` §5, `docs/10` §3 item 6): an OSC 8
//! hyperlink of the cell, else a URL or `path:line[:col]` written there. Its target is shown in
//! the status bar; while Ctrl (Cmd on macOS) is held it is underlined, and a Ctrl/Cmd+click opens
//! it (`ferrum-app` checks the scheme).

use ferrum_render::Rows as _;

use super::TerminalView;
use crate::geometry::Point;
use crate::terminal::links::{self, Found, Link};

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
    /// (the status bar and, with the key held, the underline change).
    pub fn hover(&mut self, point: Point) -> bool {
        let cell = self.cell_at(point);
        if cell.is_some() && cell == self.hover_cell {
            return false; // the same cell: the same link
        }
        self.hover_cell = cell;
        let found = cell.and_then(|cell| self.link_at_cell(cell));
        self.set_hovered(found)
    }

    /// After output (B-4): the link at the hovered cell again. While it is the same link it is
    /// kept as it is, compared in place (no allocation), so its status-bar target and underline
    /// stay; `true` when it changed.
    pub(super) fn look_again(&mut self) -> bool {
        let Some(cell) = self.hover_cell else { return false };
        if self.hovered.as_ref().is_some_and(|(row, _)| *row == cell.1) && self.hover_is_still(cell)
        {
            return false;
        }
        let found = self.link_at_cell(cell);
        self.set_hovered(found)
    }

    /// Sets the hovered link; `true` when it changed.
    fn set_hovered(&mut self, found: Option<(u16, Found)>) -> bool {
        let changed = found != self.hovered;
        if changed {
            self.hover_target.clear();
            if let Some((_, found)) = &found {
                self.hover_target.push_str(&found.link.target());
            }
        }
        self.hovered = found;
        changed
    }

    /// Whether the hovered link is still the one at `(col, row)`.
    fn hover_is_still(&mut self, (col, row): (u16, u16)) -> bool {
        let (Some(cache), Some((_, found))) = (self.cache.as_ref(), self.hovered.as_ref()) else {
            return false;
        };
        match cache.link(row, col) {
            Some((uri, start, end)) => {
                matches!(&found.link, Link::Url(url) if url == uri)
                    && (start, end) == (found.start, found.end)
            }
            None => cache
                .row(row)
                .is_some_and(|cells| links::still(found, &cells, col, &mut self.link_scratch)),
        }
    }

    /// The pointer left the pane; `true` when a link was hovered.
    pub fn unhover(&mut self) -> bool {
        self.hover_cell = None;
        self.hovered.take().is_some()
    }

    /// The link at `point` (a Ctrl/Cmd+click).
    pub fn link_under(&mut self, point: Point) -> Option<Link> {
        self.link_at(point).map(|(_, found)| found.link)
    }

    /// The link the pointer is on.
    pub fn hovered_link(&self) -> Option<&Link> {
        self.hovered.as_ref().map(|(_, found)| &found.link)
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

    /// The link at `point`, with its view row.
    fn link_at(&mut self, point: Point) -> Option<(u16, Found)> {
        let cell = self.cell_at(point)?;
        self.link_at_cell(cell)
    }

    /// The link at `(col, row)`, with its view row.
    fn link_at_cell(&mut self, (col, row): (u16, u16)) -> Option<(u16, Found)> {
        let cache = self.cache.as_ref()?;
        if let Some((uri, start, end)) = cache.link(row, col) {
            return Some((row, Found { link: Link::Url(uri.to_owned()), start, end }));
        }
        let found = links::detect(&cache.row(row)?, col, &mut self.link_scratch)?;
        Some((row, found))
    }

    /// The cells to underline (row, first and last column): the hovered link while the key is
    /// held.
    pub(super) fn underlined(&self) -> Option<(u16, u16, u16)> {
        let (row, found) =
            self.hovered.as_ref().filter(|_| self.link_modifier == LinkModifier::Held)?;
        Some((*row, found.start, found.end))
    }
}
