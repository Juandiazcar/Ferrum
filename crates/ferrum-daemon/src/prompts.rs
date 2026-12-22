//! The prompts of a session (`docs/09` §5: jump to the previous or next prompt, prompt marks in
//! the scrollbar), listed on the worker over a [`HistorySnapshot`] and the screen's marks.
//!
//! A shell marks its prompts with `OSC 133;A`; the terminal keeps the mark as one bit of the
//! flags every line has anyway (`docs/02` §3.1), so marks cost nothing while nobody asks, follow
//! their line through scrolling, eviction, spilling and reflow, and a flood of them changes the
//! same bit. The list is made on request and holds at most [`MAX_LIST_ITEMS`] lines.

use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use ferrum_proto::{MAX_LIST_ITEMS, SessionId};
use ferrum_scrollback::{HistorySnapshot, LineCursor, LineFlags};
use ferrum_vt::{EventSink, Mode, Terminal};

use crate::worker::{Done, Stamp};

/// A `ListPrompts`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PromptAsk {
    /// The client's number for the request.
    pub request: u64,
    /// The stable line whose neighbors are wanted.
    pub line: u64,
}

/// What a listing reads: the history at one moment and which screen rows have a mark.
pub struct PromptInput {
    history: HistorySnapshot,
    screen: Vec<bool>,
    first_line: u64,
}

impl PromptInput {
    /// Takes the history handles and the marks of the screen of `term`. The alternate screen has
    /// no prompts: what a program marks there is not in the history.
    pub fn of<S: EventSink>(term: &Terminal<S>) -> Self {
        let grid = term.grid();
        let rows = if term.modes().contains(Mode::ALT_SCREEN) { 0 } else { grid.lines() };
        let has_mark =
            |y| grid.row(y).is_some_and(|row| row.flags().contains(LineFlags::PROMPT_MARK));
        Self {
            history: term.scrollback().snapshot(),
            screen: (0..rows).map(has_mark).collect(),
            first_line: term.scrollback().dropped_lines(),
        }
    }
}

/// A listing of the prompts of a session for `ListPrompts`.
pub(crate) struct PromptJob {
    pub(crate) client: u64,
    pub(crate) session: SessionId,
    pub(crate) input: PromptInput,
    pub(crate) ask: PromptAsk,
    pub(crate) stamp: Stamp,
    pub(crate) cancel: Arc<AtomicBool>,
}

/// The prompts found, by stable lines.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct PromptList {
    /// The oldest line the session holds.
    pub first_line: u64,
    /// The last prompt above the line asked for.
    pub previous: Option<u64>,
    /// The first prompt below it.
    pub next: Option<u64>,
    /// The prompts, oldest first: all of them, or an even sample when there are more than
    /// [`MAX_LIST_ITEMS`].
    pub lines: Vec<u64>,
}

/// Lists the prompts of `input` and the ones around `line`. `cancel` is checked at every row: once
/// it is set there is no list.
pub fn prompts(input: &PromptInput, line: u64, cancel: &AtomicBool) -> Option<PromptList> {
    let mut list = PromptList { first_line: input.first_line, ..PromptList::default() };
    let mut sample = Sample { every: 1, seen: 0 };
    let mut cursor = LineCursor::new();
    let history = input.history.len();
    let marks = (0..history)
        .map(|index| match input.history.read_line(index, &mut cursor) {
            Ok(Some(decoded)) => decoded.flags.contains(LineFlags::PROMPT_MARK),
            // A row that cannot be read (its spill record is gone) shows no prompt.
            _ => false,
        })
        .chain(input.screen.iter().copied());
    for (at, has_mark) in (input.first_line..).zip(marks) {
        if cancel.load(Ordering::Relaxed) {
            return None;
        }
        if !has_mark {
            continue;
        }
        if at < line {
            list.previous = Some(at);
        } else if at > line && list.next.is_none() {
            list.next = Some(at);
        }
        sample.push(&mut list.lines, at);
    }
    Some(list)
}

/// Runs a listing on the worker.
pub(crate) fn list(job: PromptJob) -> Done {
    let PromptJob { client, session, input, ask, stamp, cancel } = job;
    let _span = tracing::debug_span!("prompts", session = session.0).entered();
    let list = catch_unwind(AssertUnwindSafe(|| prompts(&input, ask.line, &cancel)));
    if list.is_err() {
        tracing::error!(session = session.0, "listing the prompts panicked");
    }
    let list = list.ok().flatten().unwrap_or_default();
    Done::Prompts { client, session, ask, stamp, list }
}

/// Keeps every `every`-th prompt, doubling the step when the list is full.
struct Sample {
    every: usize,
    seen: usize,
}

impl Sample {
    fn push(&mut self, lines: &mut Vec<u64>, at: u64) {
        let is_kept = self.seen.is_multiple_of(self.every);
        self.seen += 1;
        if !is_kept {
            return;
        }
        if lines.len() == MAX_LIST_ITEMS {
            let mut index = 0;
            lines.retain(|_| {
                index += 1;
                index % 2 == 1
            });
            self.every = self.every.saturating_mul(2);
        }
        lines.push(at);
    }
}

#[cfg(test)]
mod tests;
