//! Starting a session's program again (`FR-SESS-006`): the new process continues below the screen
//! and history of the one that ended, at the same size and with none of the modes it left on.

use super::Session;
use crate::encode::Term;

/// Ends what a program may leave behind: an unfinished sequence, the keyboard modes of both
/// screens, the alternate screen, reverse video, mouse and focus reports, bracketed paste, a held
/// synchronized update, a progress report, and what DECSTR covers (cursor, margins, colors).
const END_MODES: &[u8] = b"\x18\x1b[<8u\x1b[?1047l\x1b[<8u\
    \x1b[?5;9;1000;1002;1003;1004;1006;2004;2026l\x1b]9;4;0\x07\x1b[!p";

/// What the terminal parses before the new program's output. Its first line starts a row of its
/// own unless the cursor is at the start of one already.
fn prelude(term: Option<&Term>) -> Vec<u8> {
    let mut bytes = END_MODES.to_vec();
    let is_at_start = term.is_some_and(|term| {
        !term.modes().contains(ferrum_vt::Mode::ALT_SCREEN) && term.cursor().x == 0
    });
    if !is_at_start {
        bytes.extend_from_slice(b"\r\n");
    }
    bytes
}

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
        self.carry = prelude(old.term.as_deref());
        std::mem::swap(&mut self.term, &mut old.term);
        Continued::Kept
    }
}
