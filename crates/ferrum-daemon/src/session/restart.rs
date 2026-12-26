//! Starting a session's program again (`FR-SESS-006`): the new process continues below the screen
//! and history of the one that ended, at the same size and with nothing else that one set
//! ([`ferrum_vt::Terminal::start_program`]).

use super::{Session, guarded};

/// Whether a restarted session shows the terminal it had.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Continued {
    /// The screen and history stay.
    Kept,
    /// It has a blank terminal: the old one failed.
    Blank,
}

impl Session {
    /// Takes over what `old`, the same session before its restart, leaves: the terminal, its
    /// numbering and images, a size not applied yet, and the searches clients wait for. A terminal
    /// that is lent to the worker is still the session's: the new output waits until it is back.
    pub(crate) fn continue_from(&mut self, old: &mut Self) -> Continued {
        self.numbering = old.numbering;
        self.searching = old.searching.take();
        self.pending_search = old.pending_search.take();
        self.pending_size = old.pending_size.take();
        self.reflow_cancel = std::sync::Arc::clone(&old.reflow_cancel);
        (self.reflow_budget, self.reflow_resume) = (old.reflow_budget, old.reflow_resume);
        self.sealed_waiting = std::mem::take(&mut old.sealed_waiting);
        self.pictures.adopt(std::mem::take(&mut old.pictures));
        if old.has_failed() {
            return Continued::Blank;
        }
        std::mem::swap(&mut self.term, &mut old.term);
        self.is_spill_untold = old.is_spill_untold;
        self.starts_program = true;
        Continued::Kept
    }

    /// Has the terminal of a restarted session forget what the last program set, once it is here;
    /// false when that failed.
    pub(crate) fn begin_program(&mut self) -> bool {
        let Some(term) = self.term.as_deref_mut().filter(|_| self.starts_program) else {
            return true;
        };
        self.starts_program = false;
        let began = guarded(|| {
            term.start_program();
            term.sink_mut().clear_replies(); // the program that asked is gone
        });
        began.is_some()
    }
}
