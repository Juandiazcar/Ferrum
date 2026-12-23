//! Images on a session's screen (protocol 1.6, `FR-TERM-012`, `FR-TERM-013`): where they go, and
//! their pixels in pieces.
//!
//! The daemon says where the images are; the UI asks for the pixels of the ones it does not hold,
//! a piece at a time, so an image never holds back the text of a session.

use serde::{Deserialize, Serialize};

/// Most bytes of pixels in one [`DaemonMessage::ImageData`](crate::DaemonMessage).
pub const MAX_IMAGE_PIECE_BYTES: usize = 64 * 1_024;

/// What an image hangs on.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[non_exhaustive]
pub enum ImageHold {
    /// Its line: text leaves it alone.
    Line,
    /// The cells marked with [`Attrs::IMAGE`](crate::Attrs): it is shown on those only.
    Cells,
}

/// An image on the screen or in the history. Lengths are in pixels of the program's screen, whose
/// cells measured `cell` when the image was placed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct ImagePlacement {
    /// Which image. A session never uses a number twice.
    pub image: u32,
    /// The stable line of its first row (`ScreenTop`).
    pub line: u64,
    /// Its first column.
    pub col: u16,
    /// Columns it takes; it is cut at the edge of the screen.
    pub cols: u16,
    /// Rows it takes.
    pub rows: u16,
    /// Columns cut off its left and rows cut off its top.
    pub skip: (u16, u16),
    /// Where it starts in its first cell, before the cut.
    pub offset: (u16, u16),
    /// Its width and height.
    pub size: (u32, u32),
    /// Width and height of a cell.
    pub cell: (u16, u16),
    /// The part of the image shown, in its own pixels: x, y, width, height.
    pub source: [u32; 4],
    /// The stacking order: below 0 it is under the text, and below `i32::MIN / 2` under the
    /// backgrounds of the cells that have one too.
    pub z: i32,
    /// What it hangs on.
    pub hold: ImageHold,
}
