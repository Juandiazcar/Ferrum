//! The macOS window presenter (`docs/02` §6, `docs/11` §4): frames are painted straight into
//! one of two `IOSurface`s, which an opaque `CALayer` over the window's view shows as its
//! contents. Core Animation composites the surface itself, with no copy of the frame.
//!
//! The two surfaces alternate, and each reports its buffer age (frames since it was last
//! presented), so a frame repaints only what changed since that surface was last shown. The
//! surfaces are made at the first frame of a size and dropped by [`LayerPresenter::release`]
//! (a hidden window) or a new size. Everything runs on the main thread, where `AppKit` lives.

use objc2_core_foundation::CFRetained;
use objc2_core_graphics::CGColorSpace;
use raw_window_handle::HasWindowHandle;

mod layer;
mod surface;

use layer::ContentLayer;
use surface::{Kept, Surface};

/// The top byte of a `BGRA` pixel: Core Animation reads it as alpha, which must be opaque. The
/// renderer leaves it 0 (the `0RGB` layout of the other platforms).
const OPAQUE: u32 = 0xFF00_0000;
/// Surfaces presented in turn.
const BUFFERS: usize = 2;

/// Why the presenter cannot show a frame.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum PresentError {
    /// The window is not an `AppKit` view.
    #[error("the window is not an AppKit view")]
    NotAppKit,
    /// Called off the main thread.
    #[error("the window presenter must run on the main thread")]
    NotMainThread,
    /// The view has no layer.
    #[error("the window's view has no layer")]
    NoLayer,
    /// No surface of that size could be made (width, height).
    #[error("no IOSurface of {0}×{1} pixels")]
    Surface(u32, u32),
    /// The surface could not be locked (the `IOReturn`).
    #[error("the IOSurface could not be locked ({0})")]
    Lock(i32),
    /// The presenter has no size (released, or sized 0).
    #[error("the window presenter has no size")]
    Empty,
}

/// A rectangle of the frame that changed, in pixels.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Region {
    /// Left edge.
    pub x: u32,
    /// Top edge.
    pub y: u32,
    /// Width.
    pub width: u32,
    /// Height.
    pub height: u32,
}

/// A surface and the frames since it was presented (0: never painted).
#[derive(Debug)]
struct Buffer {
    surface: Surface,
    age: u8,
    /// Spared: the system may discard it, and it does not count in the process's memory.
    spared: bool,
}

/// The window's frames on macOS.
#[derive(Debug)]
pub struct LayerPresenter {
    layer: ContentLayer,
    color_space: Option<CFRetained<CGColorSpace>>,
    buffers: [Option<Buffer>; BUFFERS],
    /// The surface painted next.
    back: usize,
    size: (u32, u32),
}

impl LayerPresenter {
    /// The presenter of `window`, with no size yet.
    ///
    /// # Errors
    /// The window is not an `AppKit` view, has no layer, or this is not the main thread.
    pub fn new(window: &impl HasWindowHandle) -> Result<Self, PresentError> {
        Ok(Self {
            layer: ContentLayer::new(window)?,
            // The color space the renderer's colors are in (`softbuffer`'s on the other OS).
            color_space: CGColorSpace::new_device_rgb(),
            buffers: [None, None],
            back: 0,
            size: (0, 0),
        })
    }

    /// Frames of `width` × `height` pixels from now on (the view's new size or scale); the
    /// layer follows the view. A new size drops the surfaces, made again at the next frame.
    pub fn resize(&mut self, width: u32, height: u32) {
        self.layer.fit();
        if self.size != (width, height) {
            self.size = (width, height);
            self.buffers = [None, None];
        }
    }

    /// Drops the surfaces and shows nothing (a minimized or covered window); the next
    /// [`resize`](Self::resize) sizes it again.
    pub fn release(&mut self) {
        self.layer.show(None);
        self.buffers = [None, None];
        self.size = (0, 0);
    }

    /// The frame size in pixels; `(0, 0)` when released.
    pub fn size(&self) -> (u32, u32) {
        self.size
    }

    /// Bytes of the surfaces the process's memory counts now: the shown one, and the other
    /// one only while it is being painted (a spared surface does not count).
    pub fn surface_bytes(&self) -> u64 {
        let held = self.buffers.iter().flatten().filter(|buffer| !buffer.spared);
        held.map(|buffer| buffer.surface.bytes()).fold(0, u64::saturating_add)
    }

    /// The next surface to paint, locked for the CPU. A surface whose pixels the system
    /// discarded while it waited has age 0.
    ///
    /// # Errors
    /// No size, or the surface could not be made or locked.
    pub fn next_frame(&mut self) -> Result<Frame<'_>, PresentError> {
        let (width, height) = self.size;
        if width == 0 || height == 0 {
            return Err(PresentError::Empty);
        }
        let slot = self.buffers.get_mut(self.back).ok_or(PresentError::Empty)?;
        if slot.is_none() {
            let surface = Surface::new(self.size, self.color_space.as_deref())?;
            *slot = Some(Buffer { surface, age: 0, spared: false });
        }
        let buffer = slot.as_mut().ok_or(PresentError::Empty)?;
        if buffer.spared && buffer.surface.keep() == Kept::Discarded {
            buffer.age = 0;
        }
        buffer.spared = false;
        buffer.surface.lock()?;
        Ok(Frame { presenter: self, locked: true })
    }

    fn back_buffer(&mut self) -> Option<&mut Buffer> {
        self.buffers.get_mut(self.back)?.as_mut()
    }

    /// Lets the system discard the surface painted next while it waits: only the shown one
    /// must keep its pixels, so a window at rest holds one frame.
    fn spare_back(&mut self) {
        if let Some(buffer) = self.back_buffer() {
            buffer.surface.spare();
            buffer.spared = true;
        }
    }
}

/// A locked surface being painted; [`present`](Self::present) shows it, dropping it unpresented
/// unlocks it and keeps the shown frame.
#[derive(Debug)]
pub struct Frame<'a> {
    presenter: &'a mut LayerPresenter,
    /// The surface is still locked (not presented).
    locked: bool,
}

impl Frame<'_> {
    /// Frames since this surface was last presented: 0 when it holds no frame (repaint all).
    pub fn age(&mut self) -> u8 {
        self.presenter.back_buffer().map_or(0, |buffer| buffer.age)
    }

    /// The pixels as `0RGB` words, rows of exactly the frame's width.
    pub fn pixels(&mut self) -> &mut [u32] {
        self.presenter.back_buffer().map_or(&mut [], |buffer| buffer.surface.pixels_mut())
    }

    /// Shows the frame; `damage` covers every pixel painted into it.
    pub fn present(mut self, damage: &[Region]) {
        let width = self.presenter.size.0;
        make_opaque(self.pixels(), width, damage);
        let presenter = &mut *self.presenter;
        let back = presenter.back;
        for (index, buffer) in presenter.buffers.iter_mut().enumerate() {
            let Some(buffer) = buffer else { continue };
            buffer.age = if index == back { 1 } else { aged(buffer.age) };
        }
        if let Some(buffer) = presenter.buffers.get(back).and_then(Option::as_ref) {
            buffer.surface.unlock();
            presenter.layer.show(Some(buffer.surface.object()));
        }
        presenter.back = (back + 1) % BUFFERS;
        presenter.spare_back();
        self.locked = false;
    }
}

impl Drop for Frame<'_> {
    fn drop(&mut self) {
        if !self.locked {
            return;
        }
        if let Some(buffer) = self.presenter.back_buffer() {
            buffer.surface.unlock();
        }
        self.presenter.spare_back();
    }
}

/// One frame older; a never painted surface stays 0.
fn aged(age: u8) -> u8 {
    if age == 0 { 0 } else { age.saturating_add(1) }
}

/// Sets the alpha byte of the pixels in `damage` (rows `width` pixels long).
fn make_opaque(pixels: &mut [u32], width: u32, damage: &[Region]) {
    let width = usize::try_from(width).unwrap_or(usize::MAX);
    for region in damage {
        let (x, y) = (to_usize(region.x), to_usize(region.y));
        let end = x.saturating_add(to_usize(region.width)).min(width);
        for row in y..y.saturating_add(to_usize(region.height)) {
            let start = row.saturating_mul(width);
            let line = pixels.get_mut(start.saturating_add(x)..start.saturating_add(end));
            line.into_iter().flatten().for_each(|pixel| *pixel |= OPAQUE);
        }
    }
}

fn to_usize(value: u32) -> usize {
    usize::try_from(value).unwrap_or(usize::MAX)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_damage_is_made_opaque() {
        let mut pixels = vec![0x0012_3456; 12];
        make_opaque(&mut pixels, 4, &[Region { x: 1, y: 1, width: 2, height: 5 }]);
        let opaque: Vec<usize> =
            (0..12).filter(|&i| pixels.get(i).is_some_and(|p| p >> 24 == 0xFF)).collect();
        assert_eq!(opaque, [5, 6, 9, 10], "rows 1-2, columns 1-2; rows past the end ignored");
        assert!(pixels.iter().all(|p| p & 0x00FF_FFFF == 0x12_3456), "colors untouched");
    }

    #[test]
    fn regions_past_the_edges_are_clipped() {
        let mut pixels = vec![0; 4];
        make_opaque(&mut pixels, 2, &[Region { x: 1, y: 0, width: u32::MAX, height: u32::MAX }]);
        assert_eq!(pixels, [0, OPAQUE, 0, OPAQUE]);
    }

    #[test]
    fn ages_count_frames_since_presented() {
        assert_eq!(aged(0), 0, "a surface never painted stays unusable");
        assert_eq!(aged(1), 2);
        assert_eq!(aged(u8::MAX), u8::MAX);
    }
}
