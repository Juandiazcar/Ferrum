//! Prompt navigation (`docs/09` §5, OSC 133): *Previous prompt* and *Next prompt* put a prompt on
//! the first row of the view. The daemon knows where the prompts are (`ListPrompts`, protocol
//! 1.5); one question is out at a time, and the presses made meanwhile wait for its answer, so a
//! held key moves one prompt per press and never floods the daemon.

use super::TerminalView;
use super::find::Toward;
use crate::action::Action;

/// The daemon's answer (`DaemonMessage::Prompts`).
#[derive(Debug)]
pub(crate) struct PromptList<'a> {
    pub(crate) request: u64,
    pub(crate) numbering: u32,
    pub(crate) first_line: u64,
    pub(crate) previous: Option<u64>,
    pub(crate) next: Option<u64>,
    pub(crate) lines: &'a [u64],
}

/// What an answer did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Jumped {
    /// It answered an older question, or lines numbered in another way.
    Ignored,
    /// The marks are known, and the view jumped if it was asked to.
    Shown,
    /// A jump was asked for and the session has no prompt.
    NoPrompts,
}

/// The question out and what is to be done with its answer.
#[derive(Debug, Default)]
pub(super) struct Asking {
    /// The number of the last question.
    request: u64,
    is_waiting: bool,
    /// Presses not done yet: positive toward older prompts.
    jumps: i32,
}

impl TerminalView {
    /// Whether a jump waits for the daemon's answer.
    pub(crate) fn is_jumping(&self) -> bool {
        self.asking.jumps != 0
    }

    /// *Previous prompt* (`Older`) or *Next prompt*.
    pub(crate) fn jump_prompt(&mut self, toward: Toward, out: &mut Vec<Action>) {
        let step = match toward {
            Toward::Older => 1,
            Toward::Newer => -1,
        };
        self.asking.jumps = self.asking.jumps.saturating_add(step);
        let _asked = self.ask_prompts(out); // else after the answer under way
    }

    /// Whether a question is out.
    pub(super) fn is_asking(&self) -> bool {
        self.asking.is_waiting
    }

    /// Asks for the prompts around the first line of the view, unless a question is out; `true`
    /// when it asked.
    pub(crate) fn ask_prompts(&mut self, out: &mut Vec<Action>) -> bool {
        let (Some(session), Some((_, line))) = (self.session(), self.view_start()) else {
            return false;
        };
        if self.asking.is_waiting {
            return false;
        }
        self.asking.is_waiting = true;
        self.marks_asked();
        self.asking.request += 1;
        out.push(Action::ListPrompts { session, request: self.asking.request, line });
        true
    }

    /// A new screen: whatever was asked before was about another one.
    pub(super) fn forget_prompts(&mut self) {
        (self.asking.is_waiting, self.asking.jumps) = (false, 0);
        self.asking.request += 1; // an answer under way is an older one now
        self.scrollbar.forget();
    }

    /// The daemon's answer: the marks for the scrollbar, and the next of the jumps asked for.
    pub(crate) fn prompts_listed(
        &mut self,
        list: &PromptList<'_>,
        out: &mut Vec<Action>,
    ) -> Jumped {
        if !self.asking.is_waiting || list.request != self.asking.request {
            return Jumped::Ignored;
        }
        self.asking.is_waiting = false;
        let jumps = std::mem::take(&mut self.asking.jumps);
        if self.select.top.is_none_or(|(numbering, _)| numbering != list.numbering) {
            return Jumped::Ignored;
        }
        self.scrollbar.set_prompts((list.numbering, list.first_line), list.lines);
        let (target, left) = match jumps {
            0 => return Jumped::Shown,
            1.. => (list.previous, jumps - 1),
            _ => (list.next, jumps + 1),
        };
        match target {
            Some(line) => self.show_line(line, 0, out),
            None if list.lines.is_empty() => return Jumped::NoPrompts,
            None if jumps < 0 => self.back_to_live(out),
            None => return Jumped::Shown, // no older one: the other presses would not move either
        }
        self.asking.jumps = left;
        if left != 0 {
            let _asked = self.ask_prompts(out);
        }
        Jumped::Shown
    }
}

#[cfg(test)]
mod tests;
