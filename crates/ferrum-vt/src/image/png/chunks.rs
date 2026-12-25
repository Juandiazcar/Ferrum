//! The chunks of a PNG file that its pixels need. The others never reach the PNG decoder, which
//! would read a run of small or empty ones in one go, and keep the large ones.

use std::io::{self, BufRead, ErrorKind, Read, Seek, SeekFrom};
use std::mem::replace;

use crate::image::bytes::read_buffered;

const SIGNATURE: [u8; 8] = *b"\x89PNG\r\n\x1a\n";
/// Length and type of a chunk.
const HEAD_BYTES: usize = 8;
const CRC_BYTES: u64 = 4;
const IHDR_BYTES: u32 = 13;
/// 256 colors, and an alpha for each.
const MAX_PLTE_BYTES: u32 = 768;
const MAX_TRNS_BYTES: u32 = 256;
/// Where the header has the size of the image and what its pixels are, after the signature and the
/// head of its chunk.
const HEADER_AT: usize = 16;

/// What the header says, not checked.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Header {
    pub(super) size: (u32, u32),
    /// Bits of a sample.
    pub(super) depth: u8,
    /// Its color type, as PNG numbers them.
    pub(super) color: u8,
    /// The palette, or one color, has alphas of its own.
    pub(super) has_alphas: bool,
}

/// Reads the chunks the pixels need from a file.
pub(super) struct Chunks<R> {
    file: R,
    /// Bytes to hand out before more of the file, and how many were: all up to the first pixels,
    /// after that the head of a chunk.
    ahead: Vec<u8>,
    given: usize,
    /// The head of the next chunk, as far as it was read.
    head: Vec<u8>,
    /// Bytes to hand out from the file.
    pass: u64,
    /// Bytes of it to leave out before that.
    skip: u64,
    /// The header, the palette and its alphas went out: a file has one of each.
    header: bool,
    palette: bool,
    alphas: bool,
}

fn invalid() -> io::Error {
    ErrorKind::InvalidData.into()
}

impl<R: BufRead> Chunks<R> {
    pub(super) fn new(file: R) -> Self {
        Self {
            file,
            ahead: Vec::new(),
            given: 0,
            head: Vec::with_capacity(HEAD_BYTES),
            pass: SIGNATURE.len() as u64,
            skip: 0,
            header: false,
            palette: false,
            alphas: false,
        }
    }

    /// Reads up to the pixels. After [`ErrorKind::WouldBlock`], it goes on when it is called again.
    pub(super) fn open(&mut self) -> io::Result<()> {
        loop {
            while self.pass > 0 {
                let bytes = self.file.fill_buf()?;
                let count = bytes.len().min(clamped(self.pass));
                self.ahead.extend_from_slice(bytes.get(..count).unwrap_or_default());
                self.took(count)?;
            }
            if !self.ahead.starts_with(&SIGNATURE) {
                return Err(invalid());
            }
            let kind = self.next()?;
            self.ahead.append(&mut self.head);
            match &kind {
                b"IDAT" => return Ok(()),
                b"IEND" => return Err(ErrorKind::UnexpectedEof.into()),
                _ => {}
            }
        }
    }

    /// What the header says, once the file is open.
    pub(super) fn header(&self) -> Option<Header> {
        let (size, rest) = self.ahead.get(HEADER_AT..)?.split_first_chunk::<8>()?;
        let [width @ .., _, _, _, _] = *size;
        let [_, _, _, _, height @ ..] = *size;
        let size = (u32::from_be_bytes(width), u32::from_be_bytes(height));
        let [depth, color, ..] = *rest else { return None };
        Some(Header { size, depth, color, has_alphas: self.alphas })
    }

    /// `count` bytes of the file went out.
    fn took(&mut self, count: usize) -> io::Result<()> {
        if count == 0 {
            return Err(ErrorKind::UnexpectedEof.into());
        }
        self.file.consume(count);
        self.pass = self.pass.saturating_sub(u64::try_from(count).unwrap_or(u64::MAX));
        Ok(())
    }

    /// Goes to the next chunk to hand out, with its head in `head`; returns its type. The end of
    /// the file is taken for the end of the image, whose head has no data after it.
    fn next(&mut self) -> io::Result<[u8; 4]> {
        loop {
            while self.skip > 0 {
                let count = self.file.fill_buf()?.len().min(clamped(self.skip));
                if count == 0 {
                    return Ok(*b"IEND");
                }
                self.file.consume(count);
                self.skip -= u64::try_from(count).unwrap_or(self.skip);
            }
            while let Some(missing) = HEAD_BYTES.checked_sub(self.head.len()).filter(|&n| n > 0) {
                let bytes = self.file.fill_buf()?;
                let count = bytes.len().min(missing);
                if count == 0 {
                    self.head.clear();
                    return Ok(*b"IEND");
                }
                self.head.extend_from_slice(bytes.get(..count).unwrap_or_default());
                self.file.consume(count);
            }
            let (length, kind) = self.parsed().ok_or_else(invalid)?;
            let all = u64::from(length) + CRC_BYTES;
            if self.is_needed(kind, length)? {
                self.pass = all;
                return Ok(kind);
            }
            self.head.clear();
            self.skip = all;
        }
    }

    /// Length and type of the chunk of `head`.
    fn parsed(&self) -> Option<(u32, [u8; 4])> {
        let (length, kind) = self.head.split_first_chunk::<4>()?;
        Some((u32::from_be_bytes(*length), *kind.first_chunk()?))
    }

    fn is_needed(&mut self, kind: [u8; 4], length: u32) -> io::Result<bool> {
        let (is_needed, is_valid) = match &kind {
            b"IHDR" => (!replace(&mut self.header, true), length == IHDR_BYTES),
            b"PLTE" => (!replace(&mut self.palette, true), length <= MAX_PLTE_BYTES),
            b"tRNS" => (!replace(&mut self.alphas, true), length <= MAX_TRNS_BYTES),
            b"IDAT" => (length > 0, true),
            b"IEND" => (true, length == 0),
            _ => (false, true),
        };
        if is_valid { Ok(is_needed) } else { Err(invalid()) }
    }
}

fn clamped(bytes: u64) -> usize {
    usize::try_from(bytes).unwrap_or(usize::MAX)
}

impl<R: BufRead> BufRead for Chunks<R> {
    fn fill_buf(&mut self) -> io::Result<&[u8]> {
        if self.given == self.ahead.len() && self.pass == 0 {
            self.next()?;
            self.ahead.clear();
            self.given = 0;
            self.ahead.append(&mut self.head);
        }
        if let Some(ahead) = self.ahead.get(self.given..).filter(|ahead| !ahead.is_empty()) {
            return Ok(ahead);
        }
        if self.pass == 0 {
            return Ok(&[]);
        }
        let bytes = self.file.fill_buf()?;
        Ok(bytes.get(..clamped(self.pass)).unwrap_or(bytes))
    }

    fn consume(&mut self, amount: usize) {
        if self.given < self.ahead.len() {
            self.given = self.ahead.len().min(self.given + amount);
        } else {
            self.pass = self.pass.saturating_sub(u64::try_from(amount).unwrap_or(u64::MAX));
            self.file.consume(amount);
        }
    }
}

impl<R: BufRead> Read for Chunks<R> {
    fn read(&mut self, out: &mut [u8]) -> io::Result<usize> {
        read_buffered(self, out)
    }
}

/// The decoder asks for it and never uses it.
impl<R> Seek for Chunks<R> {
    fn seek(&mut self, _: SeekFrom) -> io::Result<u64> {
        Err(ErrorKind::Unsupported.into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn chunk(kind: [u8; 4], data: &[u8]) -> Vec<u8> {
        let length = u32::try_from(data.len()).unwrap().to_be_bytes();
        [&length[..], &kind, data, b"sums"].concat()
    }

    /// The decoder reads a run of empty ones in one go, however long it is.
    #[test]
    fn chunks_without_pixels_do_not_reach_the_decoder() {
        let header = [&SIGNATURE[..], &chunk(*b"IHDR", &[1; 13])].concat();
        let pixels = [chunk(*b"IDAT", b"some"), chunk(*b"IDAT", b"more")];
        let nothing = [chunk(*b"IDAT", b""), chunk(*b"teSt", b"text")].concat().repeat(3);
        let end = chunk(*b"IEND", b"");
        let [first, second] = &pixels;
        let file = [&header[..], &nothing, first, &nothing, second, &nothing, &end].concat();
        let mut chunks = Chunks::new(&file[..]);
        chunks.open().unwrap();
        let mut out = Vec::new();
        chunks.read_to_end(&mut out).unwrap();
        assert_eq!(out, [&header[..], first, second, &end].concat());
    }
}
