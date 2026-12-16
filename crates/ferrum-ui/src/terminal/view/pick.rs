//! Picking a link by keyboard (*Open link*, `FR-TERM-016`, maintainer decision Q-54): the last
//! link of the rows shown, then the ones before it, underlined and with its target in the status
//! bar as a hovered link under Ctrl/Cmd. The pick ends when the rows or the focus change.

use std::iter;

use super::TerminalView;
use super::hover::set_link;
use crate::terminal::links::{self, Found, Link, Place};

impl TerminalView {
    /// Picks the last visible link, or the one before the picked link (after the first, the last
    /// again); `false` when there is none.
    pub fn pick_link(&mut self) -> bool {
        self.picked = self.previous_link();
        self.picked_target.clear();
        if let Some(found) = &self.picked {
            self.picked_target.push_str(&found.link.target());
        }
        self.picked.is_some()
    }

    /// Ends the picking: the link picked, if one was.
    pub fn end_pick(&mut self) -> Option<Link> {
        self.picked.take().map(|found| found.link)
    }

    /// What the status bar shows for the link picked.
    pub fn picked_target(&self) -> Option<&str> {
        self.picked.as_ref().map(|_| self.picked_target.as_str())
    }

    /// The link before the picked one in reading order, from the end once past the first.
    fn previous_link(&mut self) -> Option<Found> {
        let size = self.cache.as_ref()?.size();
        let (row, limit) = self.picked.as_ref().map_or((size.rows, 0), |found| found.start);
        let whole = |row| (row, size.cols);
        iter::once((row, limit))
            .chain((0..row).rev().map(whole))
            .chain((row..size.rows).rev().map(whole))
            .find_map(|limit| self.last_link_before(limit))
    }

    /// The last link that starts on the row of the cell `limit` and before it: an OSC 8 one or one
    /// written in the text.
    fn last_link_before(&mut self, limit: Place) -> Option<Found> {
        let cache = self.cache.as_ref()?;
        let set = (0..limit.1).rev().find_map(|col| set_link(cache, (limit.0, col)));
        let set = set.filter(|(_, start, _)| start.0 == limit.0);
        let written = links::last_before(cache, limit, &mut self.link_scratch);
        match (set, written) {
            (Some((_, _, end)), Some(written)) if written.end > end => Some(written),
            (Some((uri, start, end)), _) => {
                Some(Found { link: Link::Url(uri.to_owned()), start, end })
            }
            (None, written) => written,
        }
    }
}
