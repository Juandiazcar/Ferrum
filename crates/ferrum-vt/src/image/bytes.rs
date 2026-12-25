//! The data of an image while it comes and until it is decoded: in blocks, so that it grows
//! without a copy and takes from the [`ImageRoom`] what it really allocates.

use std::io::{self, BufRead, ErrorKind, Read};

use super::records::Records;
use super::room::{ImageRoom, Reserved};

/// Bytes allocated at a time.
const BLOCK_BYTES: usize = 16 * 1_024;
/// Bytes a decoder reads in one step: well under a millisecond of work, whatever they say.
const STEP_BYTES: usize = 64 * 1_024;

/// The data of one image as the program sent it.
#[derive(Debug)]
pub struct ImageBytes {
    /// All full but the last one.
    blocks: Records<Vec<u8>>,
    len: usize,
    /// What the blocks take.
    held: Reserved,
}

/// The room of the images is used up, or the image takes more than its part of it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct NoRoom;

impl ImageBytes {
    pub(crate) fn new(room: &ImageRoom) -> Self {
        Self { blocks: Records::new(room), len: 0, held: room.nothing() }
    }

    /// A copy of `bytes`; `None` when `room` does not have the space.
    pub fn copy(bytes: &[u8], room: &ImageRoom) -> Option<Self> {
        let mut copy = Self::new(room);
        copy.push(bytes).is_ok().then_some(copy)
    }

    /// Bytes in it.
    pub fn len(&self) -> usize {
        self.len
    }

    /// Whether there are none.
    pub fn is_empty(&self) -> bool {
        self.len == 0
    }

    pub(crate) fn push(&mut self, mut bytes: &[u8]) -> Result<(), NoRoom> {
        while !bytes.is_empty() {
            let used = self.blocks.last().map_or(BLOCK_BYTES, Vec::len);
            if used == BLOCK_BYTES {
                let is_allowed = self.len + BLOCK_BYTES <= self.held.room().source_limit();
                if !is_allowed {
                    return Err(NoRoom);
                }
                self.blocks.make_room()?;
                if !self.held.grow(BLOCK_BYTES) {
                    return Err(NoRoom);
                }
                self.blocks.push(Vec::with_capacity(BLOCK_BYTES))?;
            }
            let Some(block) = self.blocks.last_mut() else { return Err(NoRoom) };
            let (now, later) = bytes.split_at(bytes.len().min(BLOCK_BYTES - block.len()));
            block.extend_from_slice(now);
            self.len += now.len();
            bytes = later;
        }
        Ok(())
    }

    /// The bytes from `at` to the end of their block; none at the end.
    pub(crate) fn from(&self, at: usize) -> &[u8] {
        let block = self.blocks.get(at / BLOCK_BYTES);
        block.and_then(|block| block.get(at % BLOCK_BYTES..)).unwrap_or_default()
    }

    /// Reads them in steps ([`Paced`]).
    pub(crate) fn reader(self) -> Paced<Reader> {
        Paced::new(Reader { bytes: self, at: 0 })
    }
}

/// Reads the data of an image.
pub(crate) struct Reader {
    bytes: ImageBytes,
    at: usize,
}

impl BufRead for Reader {
    fn fill_buf(&mut self) -> io::Result<&[u8]> {
        Ok(self.bytes.from(self.at))
    }

    fn consume(&mut self, amount: usize) {
        self.at += amount;
    }
}

impl Read for Reader {
    fn read(&mut self, out: &mut [u8]) -> io::Result<usize> {
        read_buffered(self, out)
    }
}

/// `read` for a reader whose work is in `fill_buf`.
pub(crate) fn read_buffered(from: &mut impl BufRead, out: &mut [u8]) -> io::Result<usize> {
    let bytes = from.fill_buf()?;
    let count = bytes.len().min(out.len());
    if let (Some(from), Some(to)) = (bytes.get(..count), out.get_mut(..count)) {
        to.copy_from_slice(from);
    }
    from.consume(count);
    Ok(count)
}

/// Ends a step of the decoder that reads from it: after [`STEP_BYTES`] it fails once with
/// [`ErrorKind::WouldBlock`], and goes on after that. A decoder that needs a lot of data for a
/// little output, or that skips it, cannot hold its thread for longer.
pub(crate) struct Paced<R> {
    inner: R,
    /// Bytes left of the step.
    left: usize,
}

impl<R: BufRead> Paced<R> {
    pub(crate) fn new(inner: R) -> Self {
        Self { inner, left: STEP_BYTES }
    }
}

impl<R: BufRead> BufRead for Paced<R> {
    fn fill_buf(&mut self) -> io::Result<&[u8]> {
        if self.left == 0 {
            self.left = STEP_BYTES;
            return Err(ErrorKind::WouldBlock.into());
        }
        let bytes = self.inner.fill_buf()?;
        Ok(bytes.get(..self.left).unwrap_or(bytes))
    }

    fn consume(&mut self, amount: usize) {
        self.left = self.left.saturating_sub(amount);
        self.inner.consume(amount);
    }
}

impl<R: BufRead> Read for Paced<R> {
    fn read(&mut self, out: &mut [u8]) -> io::Result<usize> {
        read_buffered(self, out)
    }
}
