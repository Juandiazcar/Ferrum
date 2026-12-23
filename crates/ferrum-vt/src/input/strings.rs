//! The strings the front end captures itself: OSC, and APC for the kitty graphics protocol.

use crate::core::Core;
use crate::events::EventSink;
use crate::limits::{MAX_OSC_BYTES, OSC_BUFFER_KEEP_BYTES};

use super::sequence::{CAN, ESC, SUB};

const BEL: u8 = 0x07;
/// First byte of the only APC string with a meaning here: a kitty graphics command.
const GRAPHICS: u8 = b'G';

/// Whether the ESC that opens a string was already fed to `vte`.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum EscSeen {
    /// `vte` consumed it: it is in the escape state.
    Consumed,
    /// It is in the bytes being parsed and `vte` has not seen it.
    InBytes,
}

/// What a string is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(super) enum Family {
    /// `ESC ]`; BEL ends it too.
    #[default]
    Osc,
    /// `ESC _`.
    Apc,
}

/// Whether a string is being captured.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
enum State {
    #[default]
    Idle,
    Collecting,
    /// Over the cap, or of no use: the rest is dropped up to its terminator.
    Discarding,
}

/// The string being captured.
#[derive(Default)]
pub(super) struct Strings {
    buffer: Vec<u8>,
    state: State,
    family: Family,
}

impl Strings {
    pub(super) fn is_open(&self) -> bool {
        self.state != State::Idle
    }

    pub(super) fn open(&mut self, family: Family) {
        self.state = State::Collecting;
        self.family = family;
        self.buffer.clear();
    }

    /// Offset of the byte that ends the string.
    fn end(&self, bytes: &[u8]) -> Option<usize> {
        // perf: SIMD terminator search instead of a byte loop (bench vt_parse/ascii_8mib).
        let end = memchr::memchr3(ESC, CAN, SUB, bytes);
        if self.family == Family::Apc {
            return end;
        }
        let before = bytes.get(..end.unwrap_or(bytes.len())).unwrap_or_default();
        memchr::memchr(BEL, before).or(end)
    }

    /// Collects bytes up to a terminator and handles the string; returns the bytes consumed. An
    /// ESC terminator is left for the caller (it starts the next sequence, usually the `\` of
    /// `ESC \`). A payload that goes over `MAX_OSC_BYTES` is dropped at that byte with its
    /// buffer, and the rest of it is discarded up to its terminator (`docs/10` §3 item 9).
    pub(super) fn collect<S: EventSink>(&mut self, core: &mut Core<S>, bytes: &[u8]) -> usize {
        let is_unknown = |first| self.family == Family::Apc && first != GRAPHICS;
        if self.buffer.is_empty() && bytes.first().copied().is_some_and(is_unknown) {
            self.state = State::Discarding;
        }
        let end = self.end(bytes);
        let payload = bytes.get(..end.unwrap_or(bytes.len())).unwrap_or_default();
        let room = MAX_OSC_BYTES.saturating_sub(self.buffer.len());
        if self.state == State::Collecting && payload.len() > room {
            tracing::debug!("OSC or APC payload over the cap discarded");
            self.release();
            self.state = State::Discarding;
            return room;
        }
        if self.state == State::Collecting {
            self.buffer.extend_from_slice(payload);
        }
        let Some(end) = end else { return bytes.len() };
        let last = bytes.get(end).copied();
        if self.state == State::Collecting && matches!(last, Some(BEL | ESC)) {
            match self.family {
                Family::Osc => core.osc(&self.buffer),
                Family::Apc => core.kitty_graphics(&self.buffer),
            }
        }
        self.state = State::Idle;
        self.release();
        if last == Some(ESC) { end } else { end + 1 }
    }

    /// Empties the buffer, and frees it when a big payload made it grow.
    fn release(&mut self) {
        self.buffer.clear();
        if self.buffer.capacity() > OSC_BUFFER_KEEP_BYTES {
            self.buffer = Vec::new();
        }
    }
}

impl std::fmt::Debug for Strings {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Strings")
            .field("family", &self.family)
            .field("state", &self.state)
            .finish_non_exhaustive()
    }
}
