//! The size of a bitmap in the `sbix` table (Apple's color emoji), read without decoding it: a
//! glyph that must be made smaller to fit is then decoded once, at the size that fits.
//!
//! The strike is the one `swash` chooses, unless the font is broken. The table comes from a font file, so every read is
//! checked.

/// The number of strikes comes after the version and the flags, and their offsets after it.
const STRIKE_COUNT_AT: usize = 4;
const STRIKES_AT: usize = 8;
/// An offset is a `u32`.
const OFFSET_BYTES: usize = 4;
/// The glyph offsets of a strike start after its size and its resolution.
const GLYPHS_AT: usize = 4;
/// A glyph starts with its origin (two `i16`), then the kind of its data, then the data.
const KIND_AT: usize = 4;
const DATA_AT: usize = 8;
/// Width and height in a PNG: after the signature, and the length and name of the first chunk.
const PNG_WIDTH_AT: usize = 16;
const PNG_HEIGHT_AT: usize = 20;

/// A bitmap and the size it was drawn for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Bitmap {
    pub(crate) width: u32,
    pub(crate) height: u32,
    /// Pixels per em, not 0.
    pub(crate) ppem: u16,
}

/// The bitmap that draws `glyph` at `ppem` pixels per em: of the first strike that is large
/// enough, else of the largest one.
pub(crate) fn bitmap(table: &[u8], glyph: u16, ppem: u16) -> Option<Bitmap> {
    let count = usize::try_from(long(table, STRIKE_COUNT_AT)?).ok()?;
    let mut best: Option<Bitmap> = None;
    for index in 0..count {
        // A number of strikes that the table does not have ends here.
        let offset = long(table, index.checked_mul(OFFSET_BYTES)?.checked_add(STRIKES_AT)?)?;
        let strike = table.get(usize::try_from(offset).ok()?..)?;
        let Some(found) = in_strike(strike, glyph) else { continue };
        if found.ppem >= ppem {
            return Some(found);
        }
        if best.is_none_or(|best| found.ppem > best.ppem) {
            best = Some(found);
        }
    }
    best
}

fn in_strike(strike: &[u8], glyph: u16) -> Option<Bitmap> {
    let ppem = short(strike, 0).filter(|ppem| *ppem > 0)?;
    let mut entry = glyph_data(strike, glyph)?;
    if entry.get(KIND_AT..DATA_AT)? == b"dupe" {
        entry = glyph_data(strike, short(entry, DATA_AT)?)?;
    }
    if entry.get(KIND_AT..DATA_AT)? != b"png " {
        return None;
    }
    let png = entry.get(DATA_AT..)?;
    Some(Bitmap { width: long(png, PNG_WIDTH_AT)?, height: long(png, PNG_HEIGHT_AT)?, ppem })
}

fn glyph_data(strike: &[u8], glyph: u16) -> Option<&[u8]> {
    let at = GLYPHS_AT + usize::from(glyph) * OFFSET_BYTES;
    let [start, end] =
        [at, at + OFFSET_BYTES].map(|at| long(strike, at).and_then(|at| at.try_into().ok()));
    strike.get(start?..end?).filter(|entry| !entry.is_empty())
}

fn short(bytes: &[u8], at: usize) -> Option<u16> {
    bytes.get(at..)?.first_chunk().map(|bytes| u16::from_be_bytes(*bytes))
}

fn long(bytes: &[u8], at: usize) -> Option<u32> {
    bytes.get(at..)?.first_chunk().map(|bytes| u32::from_be_bytes(*bytes))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A glyph with the header of a PNG of `side` pixels.
    fn png(side: u32) -> Vec<u8> {
        let mut glyph = b"\0\0\0\0png ".to_vec();
        glyph.extend([0; PNG_WIDTH_AT]);
        glyph.extend(side.to_be_bytes());
        glyph.extend(side.to_be_bytes());
        glyph
    }

    fn strike(ppem: u16, glyphs: &[Vec<u8>]) -> Vec<u8> {
        let mut out = ppem.to_be_bytes().to_vec();
        out.extend([0, 72]);
        let mut at = GLYPHS_AT + (glyphs.len() + 1) * 4;
        for glyph in glyphs {
            out.extend(u32::try_from(at).unwrap().to_be_bytes());
            at += glyph.len();
        }
        out.extend(u32::try_from(at).unwrap().to_be_bytes());
        out.extend(glyphs.concat());
        out
    }

    /// Glyph 0 is in both strikes, 1 repeats it, 2 is empty, and 3 is only in the large one.
    fn table() -> Vec<u8> {
        let same = b"\0\0\0\0dupe\0\0".to_vec();
        let small = strike(20, &[png(20), same.clone(), Vec::new(), Vec::new()]);
        let large = strike(40, &[png(40), same, Vec::new(), png(44)]);
        let first = STRIKES_AT + 2 * 4;
        let mut out = vec![0, 1, 0, 1, 0, 0, 0, 2];
        for at in [first, first + small.len()] {
            out.extend(u32::try_from(at).unwrap().to_be_bytes());
        }
        out.extend(small);
        out.extend(large);
        out
    }

    #[test]
    fn the_first_strike_that_is_large_enough_counts_else_the_largest() {
        let table = table();
        let found = |glyph, ppem| bitmap(&table, glyph, ppem).map(|b| (b.width, b.ppem));
        assert_eq!(found(0, 13), Some((20, 20)));
        assert_eq!(found(0, 21), Some((40, 40)));
        assert_eq!(found(0, 99), Some((40, 40)));
        assert_eq!(found(1, 13), Some((20, 20)), "a glyph that repeats another");
        assert_eq!(found(2, 13), None, "no bitmap");
        assert_eq!(found(3, 13), Some((44, 40)), "not in the small strike");
        assert_eq!(found(9, 13), None, "no such glyph");
    }

    #[test]
    fn a_broken_table_is_no_bitmap_and_no_panic() {
        let whole = table();
        for end in 0..whole.len() {
            let _none_or_some = bitmap(&whole[..end], 0, 30);
        }
        for at in 0..whole.len() {
            let mut broken = whole.clone();
            broken[at] = 0xFF;
            for glyph in 0..5 {
                let _none_or_some = bitmap(&broken, glyph, 30);
            }
        }
    }
}
