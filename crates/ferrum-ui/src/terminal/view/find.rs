//! The matches of a search as the pane shows them (`docs/09` §5, `FR-TERM-015`): the daemon finds
//! them, by stable line numbers, so they stay on their text while output scrolls; the view keeps
//! the list of the last answer, which one is current, scrolls to it and highlights the ones on
//! view. The search starts at the bottom of the view and goes back, toward older lines.

use ferrum_proto::{FindOutcome, StableMatch};
use ferrum_render::{Highlight, Rect, Row, Rows};

use super::TerminalView;
use crate::action::Action;
use crate::terminal::Resolver;
use crate::theme::blend;

/// The theme's yellow in the palette (ANSI 3): the color of the matches.
pub(crate) const MATCH_COLOR: usize = 3;

/// Which way *Find next* and *Find previous* go.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) enum Toward {
    /// Up, to the match before.
    Older,
    /// Down, to the match after.
    Newer,
}

/// Whether the view scrolls to the current match of an answer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Reveal {
    /// The user changed the search.
    Scroll,
    /// The search only followed new output: the view stays where it is.
    Stay,
}

/// An answer of the daemon (`DaemonMessage::Matches`).
#[derive(Debug)]
pub(crate) struct Answer<'a> {
    pub(crate) numbering: u32,
    pub(crate) outcome: FindOutcome,
    /// Oldest first.
    pub(crate) matches: &'a [StableMatch],
}

/// What the search bar says about the matches.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Summary {
    /// No answer yet.
    Waiting,
    /// The expression is not valid.
    Invalid,
    /// Nothing matches.
    NoMatch,
    /// The current match, counted from the newest, of how many; whether there are older ones than
    /// the daemon lists.
    Matches { current: usize, total: usize, has_more: bool },
}

/// The matches shown.
#[derive(Debug, Default)]
pub(super) struct Finder {
    /// Oldest first; they do not overlap.
    matches: Vec<StableMatch>,
    outcome: Option<FindOutcome>,
    /// The numbering of their lines: with another one they are not shown.
    numbering: u32,
    current: Option<usize>,
    /// Where the search starts, as numbering, line and column: the current match is the newest one
    /// up to it.
    anchor: Option<(u32, u64, u16)>,
}

impl TerminalView {
    /// Starts a search at the bottom of the view.
    pub(crate) fn start_find(&mut self) {
        self.find = Finder { anchor: self.view_end(), ..Finder::default() };
    }

    /// Ends the search: no match is highlighted.
    pub(crate) fn end_find(&mut self) {
        self.find = Finder::default();
    }

    /// Forgets the matches but not where the search started (the query is empty).
    pub(crate) fn clear_matches(&mut self) {
        self.find = Finder { anchor: self.find.anchor, ..Finder::default() };
    }

    /// Shows the matches of `answer`. The current one is the newest up to where the search
    /// started or the user stepped to; when the search only follows the output, the one that was
    /// current, or, when that one is gone (evicted, or rewritten), the one before it, else the
    /// oldest.
    pub(crate) fn show_matches(
        &mut self,
        answer: &Answer<'_>,
        reveal: Reveal,
        out: &mut Vec<Action>,
    ) {
        let end = self.view_end();
        let find = &mut self.find;
        if find.anchor.is_none_or(|(numbering, ..)| numbering != answer.numbering) {
            find.anchor = end; // the lines were renumbered: start again from what is on view
        }
        // A refresh keeps the current match; a new query starts over from where the search began.
        let kept = find.current.filter(|_| reveal == Reveal::Stay);
        let kept = kept.and_then(|at| find.matches.get(at)).map(|found| (found.line, found.col));
        let begun = find.anchor.map_or((u64::MAX, u16::MAX), |(_, line, col)| (line, col));
        let upto = kept.filter(|_| find.numbering == answer.numbering).unwrap_or(begun);
        find.matches.clear();
        find.matches.extend_from_slice(answer.matches);
        (find.numbering, find.outcome) = (answer.numbering, Some(answer.outcome));
        let after = find.matches.partition_point(|found| (found.line, found.col) <= upto);
        find.current = (!find.matches.is_empty()).then(|| after.saturating_sub(1));
        if reveal == Reveal::Scroll {
            self.reveal_current(out);
        }
    }

    /// Goes to the match before or after the current one, around the ends, and scrolls to it.
    pub(crate) fn step_find(&mut self, toward: Toward, out: &mut Vec<Action>) {
        let find = &mut self.find;
        let Some(current) = find.current else { return };
        let count = find.matches.len();
        let next = match toward {
            Toward::Older => current.checked_sub(1).unwrap_or(count.saturating_sub(1)),
            Toward::Newer => (current + 1) % count.max(1),
        };
        find.current = Some(next);
        if let Some(found) = find.matches.get(next) {
            find.anchor = Some((find.numbering, found.line, found.col));
        }
        self.reveal_current(out);
    }

    /// The search bar covers `rect` of the pane: the current match never stays under it.
    pub(crate) fn cover(&mut self, rect: Rect) {
        let rows = self.grid().map_or(0, |grid| {
            let covered = rect.bottom().saturating_sub(grid.y);
            covered.div_ceil(grid.metrics.height.max(1))
        });
        self.covered_rows = u16::try_from(rows).unwrap_or(u16::MAX);
    }

    /// Whether a search shows its matches.
    pub(super) fn has_answer(&self) -> bool {
        self.find.outcome.is_some()
    }

    /// The lines of the matches; none while they are numbered in another way.
    pub(super) fn match_lines(&self) -> impl Iterator<Item = u64> + '_ {
        let is_shown = self.select.top.is_some_and(|(now, _)| now == self.find.numbering);
        self.find.matches.iter().filter(move |_| is_shown).map(|found| found.line)
    }

    /// What the search bar says.
    pub(crate) fn find_summary(&self) -> Summary {
        let total = self.find.matches.len();
        match (self.find.outcome, self.find.current) {
            (None, _) => Summary::Waiting,
            (Some(FindOutcome::InvalidPattern), _) => Summary::Invalid,
            (Some(_), None) => Summary::NoMatch,
            (Some(outcome), Some(current)) => Summary::Matches {
                current: total.saturating_sub(current),
                total,
                has_more: outcome == FindOutcome::Truncated,
            },
        }
    }

    /// The numbering and the line of the first row on view; `None` before the daemon told it.
    pub(super) fn view_start(&self) -> Option<(u32, u64)> {
        let (numbering, top) = self.select.top?;
        let offset = self.cache.as_ref()?.offset();
        Some((numbering, top.saturating_sub(u64::from(offset))))
    }

    /// The end of the last row on view.
    fn view_end(&self) -> Option<(u32, u64, u16)> {
        let (numbering, first) = self.view_start()?;
        let rows = u64::from(self.cache.as_ref()?.size().rows);
        Some((numbering, first.saturating_add(rows.saturating_sub(1)), u16::MAX))
    }

    /// Scrolls so that the current match is on view and not under the search bar: to the middle,
    /// so its context shows, and not at all when it already is.
    fn reveal_current(&mut self, out: &mut Vec<Action>) {
        let find = &self.find;
        let Some(line) = find.current.and_then(|at| find.matches.get(at)).map(|m| m.line) else {
            return;
        };
        let Some((numbering, first)) = self.view_start() else { return };
        let rows = self.cache.as_ref().map_or(0, |cache| cache.size().rows);
        let clear = first.saturating_add(u64::from(self.covered_rows));
        let is_on_view = (clear..first.saturating_add(u64::from(rows))).contains(&line);
        if numbering == find.numbering && !is_on_view {
            self.show_line(line, rows / 2, out);
        }
    }

    /// Scrolls so that `line` is on view row `row`, as far as the history reaches.
    pub(super) fn show_line(&mut self, line: u64, row: u16, out: &mut Vec<Action>) {
        let (Some((_, top)), Some(cache)) = (self.select.top, &self.cache) else { return };
        // No line is above number 0, so the history is never longer than `top`.
        let target = top.saturating_add(u64::from(row)).saturating_sub(line).min(top);
        let target = i64::try_from(target).unwrap_or(i64::MAX);
        self.scroll_history(target.saturating_sub(i64::from(cache.offset())), out);
    }
}

impl Finder {
    /// How the matches are painted while view row 0 shows the line `offset` above `top` (the
    /// numbering and line of the live screen's first row).
    pub(super) fn marks(
        &self,
        top: Option<(u32, u64)>,
        offset: u32,
        looks: (Highlight, Highlight),
    ) -> Option<MatchMarks<'_>> {
        let (numbering, top) = top?;
        let is_shown = !self.matches.is_empty() && numbering == self.numbering;
        let first = top.saturating_sub(u64::from(offset));
        is_shown.then_some(MatchMarks { find: self, first, current: looks.0, other: looks.1 })
    }
}

/// The looks of the current match (the theme's yellow under text in the background's color) and
/// of the others (`tint` percent of that yellow under their own text).
pub(super) fn match_looks(resolver: &Resolver, tint: u8) -> (Highlight, Highlight) {
    let colors = resolver.colors();
    let yellow = colors.palette.get(MATCH_COLOR).copied().unwrap_or(colors.foreground);
    let background = resolver.background();
    let look = |bg, fg| Highlight { from: 0, to: 0, bg, fg };
    (look(yellow, Some(background)), look(blend(background, yellow, tint), None))
}

/// The matches, the line of the first view row, and the looks of the current match and the others.
pub(super) struct MatchMarks<'a> {
    find: &'a Finder,
    first: u64,
    current: Highlight,
    other: Highlight,
}

/// Rows with the search matches highlighted.
pub(super) struct MatchRows<'a, R: ?Sized> {
    pub(super) inner: &'a R,
    pub(super) marks: Option<MatchMarks<'a>>,
}

impl<R: Rows + ?Sized> Rows for MatchRows<'_, R> {
    fn row(&self, y: u16) -> Option<Row<'_>> {
        self.inner.row(y)
    }

    fn highlights(&self, y: u16, out: &mut Vec<Highlight>) {
        let Some(marks) = &self.marks else { return };
        let line = marks.first.saturating_add(u64::from(y));
        let matches = &marks.find.matches;
        // They are in order and do not overlap, so their ends are in order too.
        let from = matches.partition_point(|m| (m.end_line, m.end_col) <= (line, 0));
        for (index, found) in matches.iter().enumerate().skip(from) {
            if found.line > line {
                break;
            }
            let look = if marks.find.current == Some(index) { marks.current } else { marks.other };
            out.push(Highlight {
                from: if found.line == line { found.col } else { 0 },
                to: if found.end_line == line { found.end_col } else { u16::MAX },
                ..look
            });
        }
    }
}

#[cfg(test)]
mod tests;
