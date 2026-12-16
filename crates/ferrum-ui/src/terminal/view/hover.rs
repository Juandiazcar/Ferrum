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
        let found = self.link_at(point);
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

    /// The link modifier went down or up; `true` when the underline changed.
    pub fn set_link_modifier(&mut self, key: LinkModifier) -> bool {
        let changed = key != self.link_modifier && self.hovered.is_some();
        self.link_modifier = key;
        changed
    }

    /// The link at `point`, with its view row.
    fn link_at(&mut self, point: Point) -> Option<(u16, Found)> {
        let (col, row) = self.cell_at(point)?;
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
