//! The window's widgets (`docs/02` §7): titlebar, sidebar and status bar, plus what they share:
//! pointer buttons, clicks and the damage history of a chrome region.

pub mod empty;
pub mod ended;
pub mod form;
pub(crate) mod search_bar;
pub mod set_aside;
pub mod sidebar;
pub mod status_bar;
pub mod titlebar;
pub mod tooltip;

use std::time::Instant;

use crate::geometry::Point;

/// A pointer button.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PointerButton {
    /// Left (primary).
    Left,
    /// Middle.
    Middle,
    /// Right (secondary).
    Right,
}

/// A button press: which button, where and when (for double-clicks).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Click {
    /// The button.
    pub button: PointerButton,
    /// Where, in physical pixels of the window.
    pub point: Point,
    /// When.
    pub at: Instant,
}

/// Frames of history kept per chrome region: as many as the painter of the rows keeps.
const REGION_HISTORY: usize = ferrum_render::MAX_BUFFER_AGE as usize;

/// What a chrome region looked like in the last frames, to repaint it only when the buffer
/// being painted holds an older look (`softbuffer`'s buffer age).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct RegionHistory {
    /// The look hashes of the last frames, newest first.
    frames: [Option<u64>; REGION_HISTORY],
    /// That of the frame just painted, until the next one counts it.
    last: Option<u64>,
}

impl RegionHistory {
    /// Records this frame's look `hash`; returns whether the region must be repainted: the buffer
    /// of age `age` (0: unknown) holds another look, or the last frame, which is on screen, does.
    pub fn record(&mut self, age: u8, hash: u64) -> bool {
        self.push(age, hash).iter().any(|look| *look != Some(hash))
    }

    /// The same for what lies over other regions and is painted in every frame: when it moved or
    /// went, what it covered must be painted again; where there was `nothing`, it covers no trace.
    pub fn record_over(&mut self, age: u8, hash: u64, nothing: u64) -> bool {
        let looks = self.push(age, hash);
        looks.iter().any(|look| *look != Some(hash) && *look != Some(nothing))
    }

    /// Adds this frame's look; returns those of the frame the buffer of age `age` holds and of the
    /// last one, which is on screen.
    fn push(&mut self, age: u8, hash: u64) -> [Option<u64>; 2] {
        if let Some(last) = self.last.replace(hash) {
            self.frames.rotate_right(1);
            self.frames[0] = Some(last);
        }
        let held = usize::from(age)
            .checked_sub(1)
            .and_then(|index| self.frames.get(index))
            .copied()
            .flatten();
        [held, self.frames[0]]
    }

    /// The frame just painted had no damage and was not presented: buffer ages do not count it.
    pub fn drop_last(&mut self) {
        self.last = None;
    }

    /// Forgets everything: the next frame repaints.
    pub fn clear(&mut self) {
        *self = Self::default();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_region_repaints_when_its_buffer_holds_another_look() {
        let mut history = RegionHistory::default();
        assert!(history.record(0, 1), "unknown contents");
        assert!(!history.record(1, 1), "the previous frame had the same look");
        assert!(history.record(1, 2));
        assert!(history.record(2, 2), "two frames ago it was 1");
        assert!(!history.record(2, 2));
        history.drop_last();
        assert!(history.record(3, 2), "the dropped frame is not counted: three ago it was 1");
        assert!(history.record(1, 3));
        assert!(history.record(2, 2), "the buffer has it, the screen shows another look");
        assert!(history.record(ferrum_render::MAX_BUFFER_AGE + 1, 2), "older than the history");
        history.clear();
        assert!(history.record(1, 2));
    }

    #[test]
    fn what_appears_over_a_region_leaves_nothing_to_repaint() {
        let (nothing, bar, moved) = (0, 1, 2);
        let mut history = RegionHistory::default();
        assert!(history.record_over(1, nothing, nothing), "unknown contents");
        assert!(!history.record_over(1, nothing, nothing));
        assert!(!history.record_over(2, bar, nothing), "it appears");
        assert!(!history.record_over(2, bar, nothing), "in the other buffer too");
        assert!(history.record_over(2, moved, nothing));
        assert!(history.record_over(1, nothing, nothing), "it went");
    }
}
