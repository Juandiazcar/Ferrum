//! Random access by line index.

use super::{Place, Scrollback};
use crate::chunk::{ChunkBuf, HotChunk, decode_chunk};
use crate::decode::decode_line;
use crate::error::{DecodeError, ScrollbackError};
use crate::limits::POOLED_BUFFER_KEEP_BYTES;
use crate::line::DecodedLine;

/// Caller-owned buffers for reading: the decoded line and the last two decompressed chunks, so that
/// sequential reads (scrolling, search) decompress each chunk once, also when a screen that lies
/// over the end of one is read again and again.
#[derive(Debug, Default)]
pub struct LineCursor {
    pub(super) chunk: ChunkBuf,
    /// The chunk read before that one, unless it was a large one.
    pub(super) before: ChunkBuf,
    pub(super) spill: Vec<u8>,
    pub(super) line: DecodedLine,
}

impl LineCursor {
    /// A cursor with empty buffers.
    pub fn new() -> Self {
        Self::default()
    }

    /// Heap bytes held by the buffers (two decompressed chunks, about 80 KB each at most in
    /// practice).
    pub fn capacity_bytes(&self) -> usize {
        self.chunk.capacity_bytes()
            + self.before.capacity_bytes()
            + self.spill.capacity()
            + self.line.capacity_bytes()
    }
}

/// Where a line lives: line `line` of sealed chunk `chunk`, or line `line` of an uncompressed
/// chunk.
enum Location<'s> {
    Sealed { chunk: usize, line: usize },
    Raw { lines: &'s HotChunk, line: usize },
}

impl Scrollback {
    /// Reads retained line `index` (0 = oldest). `Ok(None)` when out of range.
    ///
    /// Reading a sealed chunk decompresses it into the cursor; a spilled chunk is first read from
    /// the spill store. The returned line borrows the cursor.
    ///
    /// # Errors
    /// [`ScrollbackError`] when stored data fails validation or the spill store fails.
    pub fn read_line<'c>(
        &self,
        index: usize,
        cursor: &'c mut LineCursor,
    ) -> Result<Option<&'c DecodedLine>, ScrollbackError> {
        let Some(location) = self.locate(index) else { return Ok(None) };
        match location {
            Location::Raw { lines, line } => {
                let bytes = lines.line(line).ok_or(DecodeError::BadIndex)?;
                decode_line(bytes, &mut cursor.line)?;
            }
            Location::Sealed { chunk, line } => {
                self.load_chunk(chunk, cursor)?;
                cursor.chunk.line(line, &mut cursor.line).ok_or(DecodeError::BadIndex)??;
            }
        }
        self.check_styles(&cursor.line)?;
        Ok(Some(&cursor.line))
    }

    /// Removes the oldest retained line and returns it, decoded into `cursor`. `Ok(None)` when
    /// the store is empty. The removal counts in [`dropped_lines`](Self::dropped_lines), so a
    /// caller that rewrites the history (reflow in `ferrum-vt`) by popping the front and pushing
    /// at the back can tell by the absolute index `dropped_lines()` which lines are still the
    /// old ones. Chunks are freed as they are consumed, so rewriting needs no second copy.
    ///
    /// # Errors
    /// [`ScrollbackError`] when stored data fails validation or the spill store fails; the line
    /// is then not removed.
    pub fn pop_front<'c>(
        &mut self,
        cursor: &'c mut LineCursor,
    ) -> Result<Option<&'c DecodedLine>, ScrollbackError> {
        if self.read_line(0, cursor)?.is_none() {
            return Ok(None);
        }
        self.drop_front_line();
        Ok(Some(&cursor.line))
    }

    /// Drops the oldest retained line without reading it, for a caller that rewrites the history
    /// with [`pop_front`](Self::pop_front) and met a line it cannot read. The line counts in
    /// [`dropped_lines`](Self::dropped_lines). Does nothing when the store is empty.
    pub fn skip_front(&mut self) {
        if self.retained > 0 {
            self.drop_front_line();
        }
    }

    fn locate(&self, index: usize) -> Option<Location<'_>> {
        if index >= self.retained {
            return None;
        }
        let skipped = if self.chunks.is_empty() { self.hot_skip } else { self.head_skip };
        let mut offset = index + skipped;
        for (chunk, sealed) in self.chunks.iter().enumerate() {
            if offset < sealed.lines {
                return Some(match &sealed.place {
                    Place::Pending { lines, .. } => Location::Raw { lines, line: offset },
                    Place::Ram(_) | Place::Spilled(_) => Location::Sealed { chunk, line: offset },
                });
            }
            offset -= sealed.lines;
        }
        (offset < self.hot.len()).then_some(Location::Raw { lines: &self.hot, line: offset })
    }

    fn load_chunk(&self, index: usize, cursor: &mut LineCursor) -> Result<(), ScrollbackError> {
        let sealed = self.chunks.get(index).ok_or(DecodeError::BadIndex)?;
        if cursor.chunk.id == Some(sealed.id) {
            return Ok(());
        }
        std::mem::swap(&mut cursor.chunk, &mut cursor.before);
        if cursor.before.capacity_bytes() > POOLED_BUFFER_KEEP_BYTES {
            cursor.before = ChunkBuf::new(); // a cursor can live as long as the daemon
        }
        if cursor.chunk.id == Some(sealed.id) {
            return Ok(());
        }
        match &sealed.place {
            Place::Ram(blob) => decode_chunk(blob, &mut cursor.chunk)?,
            Place::Spilled(handle) => {
                let store = self.store.as_ref().ok_or(ScrollbackError::NoSpillStore)?;
                store.read(*handle, &mut cursor.spill)?;
                decode_chunk(&cursor.spill, &mut cursor.chunk)?;
            }
            // `locate` reads pending chunks in place; this arm is never taken.
            Place::Pending { .. } => return Err(DecodeError::BadIndex.into()),
        }
        cursor.chunk.id = Some(sealed.id);
        Ok(())
    }

    fn check_styles(&self, line: &DecodedLine) -> Result<(), DecodeError> {
        match line.runs.iter().find(|run| self.styles.get(run.style).is_none()) {
            Some(run) => Err(DecodeError::UnknownStyle(run.style.get())),
            None => Ok(()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::limits::HOT_CHUNK_LINES;
    use crate::line::{LineFlags, LineRef};
    use crate::scrollback::ScrollbackConfig;

    /// A history whose first chunk has lines of `first`, and the others lines of `text`; the first
    /// ones are sealed.
    fn history(first: &str, text: &str) -> Scrollback {
        let mut store = Scrollback::new(ScrollbackConfig::default());
        for number in 0..HOT_CHUNK_LINES * (crate::MAX_PENDING_CHUNKS + 3) {
            let text = if number < HOT_CHUNK_LINES { first } else { text };
            store.push_line(&LineRef { flags: LineFlags::NONE, text, runs: &[] }).expect("push");
        }
        let mut sealer = crate::ChunkSealer::new();
        while let Some(pending) = store.take_pending() {
            store.install(sealer.seal(pending).expect("seal")).expect("install");
        }
        store
    }

    #[test]
    fn a_large_chunk_is_not_kept_beside_the_last_one() {
        let long = "long ".repeat(POOLED_BUFFER_KEEP_BYTES / HOT_CHUNK_LINES / 4);
        for text in [&long, "a line"] {
            let store = history(&long, text);
            let mut cursor = LineCursor::new();
            for index in [HOT_CHUNK_LINES, 0, HOT_CHUNK_LINES, 0] {
                let _read = store.read_line(index, &mut cursor).expect("read").expect("line");
                assert!(cursor.before.capacity_bytes() <= POOLED_BUFFER_KEEP_BYTES);
            }
            assert!(cursor.chunk.capacity_bytes() > POOLED_BUFFER_KEEP_BYTES);
        }
    }

    /// A screen over the end of a chunk is read from the top at every notch of a scroll.
    #[test]
    fn a_screen_over_two_chunks_decompresses_each_once() {
        let mut store = history("a line", "a line");
        let mut cursor = LineCursor::new();
        let ends = [HOT_CHUNK_LINES - 1, HOT_CHUNK_LINES];
        for index in ends {
            let _read = store.read_line(index, &mut cursor).expect("read").expect("line");
        }
        for chunk in store.chunks.iter_mut().take(2) {
            assert!(matches!(chunk.place, Place::Ram(_)));
            chunk.place = Place::Ram(Vec::new().into()); // nothing to decompress any more
        }
        for index in [ends, ends].concat() {
            let read = store.read_line(index, &mut cursor).expect("read").expect("line");
            assert_eq!(read.text, "a line");
        }
    }
}
