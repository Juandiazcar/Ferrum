//! The strings the front end captures itself: OSC, and APC for the kitty graphics protocol.

use crate::core::Core;
use crate::events::EventSink;
use crate::limits::{MAX_OSC_BYTES, OSC_BUFFER_KEEP_BYTES};

use super::sequence::{CAN, ESC, SUB};

const BEL: u8 = 0x07;
/// First byte of the only APC string with a meaning here: a kitty graphics command.
const GRAPHICS: u8 = b'G';

/// How a string starts that carries an image of iTerm2, or a part of one.
const FILE: &[u8] = b"1337;File=";
const PART: &[u8] = b"1337;FilePart=";
/// Most bytes of what comes before the data of an image: keys, and the name of a file.
const MAX_IMAGE_HEAD_BYTES: usize = 4 * 1_024;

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

/// What of a string is being captured.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
enum State {
    #[default]
    Idle,
    /// Its first bytes, which say what it is.
    Start,
    /// What comes before the data of an image, up to a separator.
    Head,
    /// The data of an image, handed on as it comes.
    Image,
    /// The data of an image that got too long, which is handed on no more.
    LostImage,
    /// Any other string, whole.
    Text,
    /// Over the cap, or of no use: the rest is dropped up to its terminator.
    Discarding,
}

/// The string being captured.
#[derive(Default)]
pub(super) struct Strings {
    /// All of it, or the head of an image.
    buffer: Vec<u8>,
    /// Bytes of its payload so far.
    len: usize,
    state: State,
    family: Family,
}

impl Strings {
    pub(super) fn is_open(&self) -> bool {
        self.state != State::Idle
    }

    pub(super) fn open(&mut self, family: Family) {
        self.state = State::Start;
        self.family = family;
        self.len = 0;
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
        let end = self.end(bytes);
        let payload = bytes.get(..end.unwrap_or(bytes.len())).unwrap_or_default();
        if !payload.is_empty() && !matches!(self.state, State::Discarding | State::LostImage) {
            let room = MAX_OSC_BYTES.saturating_sub(self.len);
            if room == 0 {
                tracing::debug!("OSC or APC payload over the cap discarded");
                self.too_long(core);
                return 0;
            }
            let used = self.take(core, payload.get(..room).unwrap_or(payload));
            self.len += used;
            if used < payload.len() {
                return used;
            }
        }
        let Some(end) = end else { return bytes.len() };
        let last = bytes.get(end).copied();
        if matches!(last, Some(BEL | ESC)) {
            self.finish(core);
        } else if self.state == State::Image {
            core.abandon_transfer();
        }
        self.state = State::Idle;
        self.release();
        if last == Some(ESC) { end } else { end + 1 }
    }

    fn too_long<S: EventSink>(&mut self, core: &mut Core<S>) {
        if self.state == State::Image {
            core.image_text_too_long();
            self.state = State::LostImage;
        } else {
            self.release();
            self.state = State::Discarding;
        }
    }

    /// Takes the start of `payload`, and may leave the rest for the next call.
    fn take<S: EventSink>(&mut self, core: &mut Core<S>, payload: &[u8]) -> usize {
        match (self.state, self.family) {
            (State::Start, Family::Apc) => {
                let is_graphics = payload.first() == Some(&GRAPHICS) && core.shows_images();
                self.state = if is_graphics { State::Head } else { State::Discarding };
                usize::from(is_graphics)
            }
            (State::Start, Family::Osc) => {
                let names = [FILE, PART].into_iter().filter(|name| name.starts_with(&self.buffer));
                let missing = names.map(|name| name.len() - self.buffer.len()).min().unwrap_or(0);
                let start = payload.get(..missing).unwrap_or(payload);
                self.buffer.extend_from_slice(start);
                self.state = self.kind(core);
                start.len()
            }
            (State::Head, _) => self.take_head(core, payload),
            (State::Image, _) => {
                core.image_text(payload);
                payload.len()
            }
            _ => {
                self.buffer.extend_from_slice(payload);
                payload.len()
            }
        }
    }

    /// What an OSC is, by its start.
    fn kind<S: EventSink>(&self, core: &Core<S>) -> State {
        if self.buffer == FILE {
            if core.shows_images() { State::Head } else { State::Discarding }
        } else if self.buffer == PART {
            if core.expects_inline_part() { State::Image } else { State::Discarding }
        } else if FILE.starts_with(&self.buffer) || PART.starts_with(&self.buffer) {
            State::Start
        } else {
            State::Text
        }
    }

    /// Takes the head of an image up to its separator.
    fn take_head<S: EventSink>(&mut self, core: &mut Core<S>, payload: &[u8]) -> usize {
        let separator = if self.family == Family::Apc { b';' } else { b':' };
        let end = memchr::memchr(separator, payload);
        let head = payload.get(..end.unwrap_or(payload.len())).unwrap_or_default();
        if self.buffer.len().saturating_add(head.len()) > MAX_IMAGE_HEAD_BYTES {
            tracing::debug!("an image with too long a head was discarded");
            self.state = State::Discarding;
            return 0;
        }
        self.buffer.extend_from_slice(head);
        let Some(end) = end else { return payload.len() };
        self.state = State::Image;
        if self.family == Family::Apc {
            core.kitty_begins(&self.buffer);
        } else if !core.inline_begins(self.buffer.get(FILE.len()..).unwrap_or_default()) {
            self.state = State::Discarding;
        }
        end + 1
    }

    /// The string ended with a terminator.
    fn finish<S: EventSink>(&mut self, core: &mut Core<S>) {
        match (self.state, self.family) {
            (State::Image | State::LostImage, Family::Osc) if self.buffer == PART => {
                core.image_string_ends();
            }
            (State::Image | State::LostImage, Family::Osc) => core.inline_ends(),
            (State::Image | State::LostImage, Family::Apc) => core.kitty_ends(&self.buffer),
            (State::Head, Family::Apc) => {
                core.kitty_begins(&self.buffer);
                core.kitty_ends(&self.buffer);
            }
            (State::Start | State::Text, Family::Osc) => core.osc(&self.buffer),
            _ => {}
        }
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
