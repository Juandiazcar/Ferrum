//! The row hashes of the last frames, so that a buffer of age `n` (its pixels are those of the
//! frame painted `n` frames ago, `softbuffer`'s `Buffer::age`) is brought up to date by
//! repainting only the rows that frame has nowhere (ADR 0025 consequences).

/// Frames remembered; an older buffer is repainted in full. Two buffers taken in turn are 2
/// frames old, but the third one on macOS (ADR 0029) waits until the compositor holds both
/// others: it came back 4 to 13 frames old in 14 to 31 % of the frames of a scroll on an M2.
pub const MAX_BUFFER_AGE: u8 = 16;

const FRAMES: usize = MAX_BUFFER_AGE as usize;

/// Where the pixels of a row of the current frame are.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Pixels {
    /// In their place, in the buffer and on screen: there is nothing to do.
    Shown,
    /// In their place in the buffer; the screen shows another row there.
    Held,
    /// In the buffer, at that row.
    At(u16),
    /// Nowhere: the row has to be painted.
    Nowhere,
}

/// Row hashes of the last [`MAX_BUFFER_AGE`] frames, in a ring.
#[derive(Debug, Default)]
pub(crate) struct History {
    frames: [Vec<u64>; FRAMES],
    /// The hashes of the frame being painted (swapped into the ring by the next one).
    current: Vec<u64>,
    /// `current` is a whole frame, which the next one swaps into the ring unless it was dropped.
    is_done: bool,
    /// Index the next frame goes to.
    next: usize,
    /// Frames painted since the last reset (layout change), capped at the ring size.
    painted: usize,
}

impl History {
    /// Forgets every frame (the layout changed) and sizes the buffers for `rows` rows.
    pub(crate) fn reset(&mut self, rows: usize) {
        for frame in self.frames.iter_mut().chain(std::iter::once(&mut self.current)) {
            frame.clear();
            frame.resize(rows, 0);
        }
        (self.painted, self.is_done) = (0, false);
    }

    /// Starts a frame: the one before it goes into the ring.
    pub(crate) fn begin(&mut self) {
        if std::mem::take(&mut self.is_done) {
            self.commit();
        }
    }

    /// The frame is painted.
    pub(crate) fn finish(&mut self) {
        self.is_done = true;
    }

    /// The frame just painted was not presented: no buffer's age counts it.
    pub(crate) fn drop_last(&mut self) {
        self.is_done = false;
    }

    /// The hashes of the frame painted `age` frames ago, if remembered.
    pub(crate) fn frame(&self, age: u8) -> Option<&[u64]> {
        let age = usize::from(age);
        if age == 0 || age > self.painted {
            return None;
        }
        self.frames.get((self.next + FRAMES - age) % FRAMES).map(Vec::as_slice)
    }

    /// Records `hash` for row `index` of the current frame.
    pub(crate) fn record(&mut self, index: usize, hash: u64) {
        if let Some(slot) = self.current.get_mut(index) {
            *slot = hash;
        }
    }

    /// How many rows the text moved up (negative: down) since the frame `age` back, when moving
    /// its pixels saves painting rows; else 0.
    pub(crate) fn shift(&self, age: Option<u8>) -> i32 {
        let Some(before) = age.and_then(|age| self.frame(age)) else { return 0 };
        let same =
            |before: &[u64], now: &[u64]| before.iter().zip(now).filter(|(a, b)| a == b).count();
        let in_place = same(before, &self.current);
        let mut best = (0, in_place);
        // One changed row is painted as fast as it is looked for.
        if in_place.saturating_add(1) >= self.current.len() {
            return 0;
        }
        for shift in 1..i32::try_from(self.current.len()).unwrap_or(0) {
            let skipped = usize::try_from(shift).unwrap_or(0);
            let up = same(before.get(skipped..).unwrap_or(&[]), &self.current);
            let down = same(before, self.current.get(skipped..).unwrap_or(&[]));
            for (shift, rows) in [(shift, up), (-shift, down)] {
                if rows > best.1 {
                    best = (shift, rows);
                }
            }
        }
        best.0
    }

    /// Where the pixels of row `index` are, in a buffer that holds the frame `age` back (`None`:
    /// no frame) and whose rows moved up by `shift`.
    pub(crate) fn pixels(&self, age: Option<u8>, index: usize, shift: i32) -> Pixels {
        let hash = self.current.get(index);
        let is_in = |age, index| self.frame(age).and_then(|frame| frame.get(index)) == hash;
        let Some(age) = age else { return Pixels::Nowhere };
        if is_in(age, index) {
            return if is_in(1, index) { Pixels::Shown } else { Pixels::Held };
        }
        let from = i64::try_from(index).unwrap_or(i64::MAX).saturating_add(i64::from(shift));
        match u16::try_from(from) {
            Ok(from) if is_in(age, usize::from(from)) => Pixels::At(from),
            _ => Pixels::Nowhere,
        }
    }

    /// Records [`History::current`] as the newest frame; its buffer is reused for the next one.
    fn commit(&mut self) {
        if let Some(slot) = self.frames.get_mut(self.next) {
            std::mem::swap(slot, &mut self.current);
        }
        self.next = (self.next + 1) % FRAMES;
        self.painted = (self.painted + 1).min(FRAMES);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_frame_that_was_not_presented_is_not_counted() {
        let mut history = History::default();
        history.reset(1);
        for hash in 1..=4 {
            history.begin();
            history.record(0, hash);
            history.finish();
            if hash == 3 {
                history.drop_last();
            }
        }
        history.begin();
        assert_eq!(
            [1, 2, 3].map(|age| history.frame(age)),
            [Some(&[4][..]), Some(&[2]), Some(&[1])]
        );
    }

    #[test]
    fn a_buffer_of_age_n_compares_with_the_frame_n_back() {
        let mut history = History::default();
        history.reset(1);
        assert_eq!(history.frame(1), None, "nothing painted yet");
        let last = u64::from(MAX_BUFFER_AGE) + 2;
        for hash in 1..=last {
            history.record(0, hash);
            history.commit();
        }
        let mut pixels = |age, hash| {
            history.record(0, hash);
            history.pixels(age, 0, 0)
        };
        assert_eq!(pixels(Some(1), last), Pixels::Shown, "same as one frame back");
        assert_eq!(
            pixels(Some(2), last - 1),
            Pixels::Held,
            "the buffer has it, the screen shows another"
        );
        assert_eq!(pixels(Some(2), last), Pixels::Nowhere, "differs from two frames back");
        assert_eq!(pixels(None, last), Pixels::Nowhere, "nothing is known of the buffer");
        assert_eq!(history.frame(1), Some(&[last][..]));
        assert_eq!(history.frame(2), Some(&[last - 1][..]));
        assert_eq!(history.frame(MAX_BUFFER_AGE), Some(&[3][..]));
        assert_eq!(history.frame(MAX_BUFFER_AGE + 1), None, "older than the ring");
        assert_eq!(history.frame(0), None, "age 0: contents undefined");
        history.reset(1);
        assert_eq!(history.frame(1), None);
    }

    #[test]
    fn the_shift_is_the_one_that_keeps_the_most_rows() {
        let shift = |before: &[u64], now: &[u64]| {
            let mut history = History::default();
            history.reset(before.len());
            for frame in [before, now] {
                history.begin();
                frame.iter().enumerate().for_each(|(y, hash)| history.record(y, *hash));
                history.finish();
            }
            history.shift(Some(1))
        };
        assert_eq!(shift(&[1, 2, 3, 4, 5], &[3, 4, 5, 6, 7]), 2, "up");
        assert_eq!(shift(&[1, 2, 3, 4, 5], &[8, 9, 1, 2, 3]), -2, "down");
        assert_eq!(shift(&[1, 2, 3, 4, 5], &[1, 2, 9, 4, 5]), 0, "one row changed");
        assert_eq!(shift(&[0, 0, 1, 2], &[0, 0, 3, 4]), 0, "nothing saved");
        assert_eq!(shift(&[1, 2, 3], &[4, 5, 6]), 0);
        assert_eq!(shift(&[], &[]), 0);
    }
}
