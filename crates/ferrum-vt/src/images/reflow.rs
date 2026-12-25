//! Images during a reflow: every line gets a new number.

use ferrum_scrollback::{LineFlags, Style};

use crate::cell::Attrs;
use crate::core::Core;
use crate::events::EventSink;
use crate::rewrap::Feed;
use crate::width::{cluster_width, clusters};

/// The lines that carry images, in order, and where the reflow put them.
#[derive(Debug, Default)]
pub(crate) struct Anchors {
    /// The old number and the new one.
    lines: Vec<(u64, u64)>,
    /// How many have a new number.
    moved: usize,
}

impl Anchors {
    /// Row `old` was read and starts at line `new`; the ones before it are done.
    pub(crate) fn row_moves(&mut self, old: u64, new: u64) {
        while let Some(line) = self.lines.get_mut(self.moved).filter(|line| line.0 <= old) {
            line.1 = new;
            self.moved += 1;
        }
    }

    /// The rows from `old` on are below everything read, and start at line `new`.
    pub(crate) fn rest_moves(&mut self, old: u64, new: u64) {
        for line in self.lines.iter_mut().skip(self.moved) {
            line.1 = new.saturating_add(line.0.saturating_sub(old));
        }
        self.moved = self.lines.len();
    }

    fn new_line(&self, old: u64) -> u64 {
        let found = self.lines.binary_search_by_key(&old, |line| line.0);
        found.ok().and_then(|at| self.lines.get(at)).map_or(old, |line| line.1)
    }
}

/// The text of a row to rewrap at `cols` columns, without the blanks at its end that only carry an
/// image past the new edge: an image is cut there, it does not wrap.
pub(crate) fn cut_image<'a>(row: &Feed<'a>, cols: usize) -> &'a str {
    let is_image = |style: &Style| style.attrs & Attrs::IMAGE.bits() != 0;
    let tail = row.runs.iter().rev().take_while(|run| is_image(&run.style)).map(|run| run.len);
    let tail: usize = tail.sum();
    if tail == 0 || row.flags.contains(LineFlags::WRAPPED) {
        return row.text;
    }
    let blanks = row.text.bytes().rev().take_while(|&byte| byte == b' ').count().min(tail);
    let width: usize = clusters(row.text).map(cluster_width).sum();
    let cut = blanks.min(width.saturating_sub(cols));
    row.text.get(..row.text.len() - cut).unwrap_or(row.text)
}

impl<S: EventSink> Core<S> {
    /// The lines whose new numbers matter; allocates nothing without images.
    pub(crate) fn image_anchors(&mut self) -> Anchors {
        let Some(images) = self.settled_images() else { return Anchors::default() };
        let mut lines: Vec<_> = images.primary.iter().map(|p| (p.line, p.line)).collect();
        lines.sort_unstable();
        lines.dedup();
        Anchors { lines, moved: 0 }
    }

    /// Puts the images where their lines went.
    pub(crate) fn anchor_images(&mut self, anchors: &Anchors) {
        let Some(images) = self.settled_images() else { return };
        for placement in images.primary.iter_mut() {
            placement.line = anchors.new_line(placement.line);
        }
        self.images_changed();
    }
}
