//! The macOS presenter (`docs/02` §6, `docs/11` §3, ADR 0029): frames are painted straight into
//! an `IOSurface`, which an opaque `CALayer` over the window's view shows as its contents. Core
//! Animation composites the surface itself, with no copy of the frame.
//!
//! The compositor keeps reading a surface after the next one is shown, so a surface it still
//! reads (`IOSurfaceIsInUse`) is never painted. A frame takes a free surface other than the shown
//! one, the most recently shown (the least to repaint); when there is none, a new one is made, up
//! to three (`docs/03` §2), else the frame waits ([`PresentError::Busy`]) and the caller asks for
//! it again one display interval later ([`WindowPresenter::refresh_interval`]). Each frame
//! reports its buffer age (frames since that surface was shown), so a frame repaints only what
//! changed. The surfaces not shown are purgeable while they wait, so a window at rest counts one
//! frame of pixels; one the compositor still reads is kept until it lets go
//! ([`WindowPresenter::release_spares`], asked again one display interval later). The surfaces
//! are made as needed and dropped by [`LayerPresenter::release`] (a hidden window) or a new
//! size. Everything runs on the main thread, where `AppKit` lives.

use std::time::Duration;

use objc2_core_foundation::CFRetained;
use objc2_core_graphics::CGColorSpace;
use raw_window_handle::HasWindowHandle;

use super::layer::ContentLayer;
use super::surface::{Kept, Surface};
use super::{Canvas, PresentError, Presented, Region, WindowPresenter};

/// The top byte of a `BGRA` pixel: Core Animation reads it as alpha, which must be opaque. The
/// renderer leaves it 0 (the `0RGB` layout of the other platforms).
const OPAQUE: u32 = 0xFF00_0000;
/// Most surfaces of a window (`docs/03` §2, maintainer decision Q-49): the shown one, the one the
/// compositor may still read, and the one painted.
const MAX_SURFACES: usize = 3;

/// A surface, when it was last shown, and whether the system may discard it.
#[derive(Debug)]
struct Buffer {
    surface: Surface,
    /// The presentation that last showed it (`LayerPresenter::shown`); `None`: no frame yet.
    shown: Option<u64>,
    /// Spared: the system may discard it, and it does not count in the process's memory.
    spared: bool,
}

/// The window's frames on macOS.
#[derive(Debug)]
pub struct LayerPresenter {
    layer: ContentLayer,
    color_space: Option<CFRetained<CGColorSpace>>,
    buffers: [Option<Buffer>; MAX_SURFACES],
    /// The surface shown now.
    front: Option<usize>,
    /// The surface being painted.
    back: usize,
    /// Presentations so far.
    shown: u64,
    size: (u32, u32),
    /// The damage of the frame being painted, kept between frames.
    damage: Vec<Region>,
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
            buffers: [None, None, None],
            front: None,
            back: 0,
            shown: 0,
            size: (0, 0),
            damage: Vec::new(),
        })
    }

    /// Frames of `width` × `height` pixels from now on (the view's new size or scale); the
    /// layer follows the view. A new size drops the surfaces, made again as frames need them.
    pub fn resize(&mut self, width: u32, height: u32) {
        self.layer.fit();
        if self.size != (width, height) {
            self.size = (width, height);
            self.drop_surfaces();
        }
    }

    /// Drops the surfaces and shows nothing (a minimized or covered window); the next
    /// [`resize`](Self::resize) sizes it again.
    pub fn release(&mut self) {
        self.layer.show(None);
        self.drop_surfaces();
        self.size = (0, 0);
    }

    fn drop_surfaces(&mut self) {
        self.buffers = [None, None, None];
        self.front = None;
    }

    /// The frame size in pixels; `(0, 0)` when released.
    pub fn size(&self) -> (u32, u32) {
        self.size
    }

    /// The surfaces made for this size.
    pub fn surfaces(&self) -> usize {
        self.buffers.iter().flatten().count()
    }

    /// Bytes of the surfaces the process's memory counts now: the shown one, and another one
    /// only while it is being painted (a spared surface does not count).
    pub fn surface_bytes(&self) -> u64 {
        let held = self.buffers.iter().flatten().filter(|buffer| !buffer.spared);
        held.map(|buffer| buffer.surface.bytes()).fold(0, u64::saturating_add)
    }

    /// The next surface to paint, locked for the CPU. A surface whose pixels the system
    /// discarded while it waited has age 0.
    ///
    /// # Errors
    /// [`PresentError::Busy`] while the compositor still reads every surface but the shown one
    /// and there are already three (none is touched); no size, or the surface could
    /// not be made or locked.
    pub fn next_frame(&mut self) -> Result<Frame<'_>, PresentError> {
        let (width, height) = self.size;
        if width == 0 || height == 0 {
            return Err(PresentError::Empty);
        }
        self.back = match self.free_surface() {
            Some(index) => index,
            None => self.new_surface()?,
        };
        let buffer = self.back_buffer().ok_or(PresentError::Empty)?;
        if buffer.spared && buffer.surface.keep() == Kept::Discarded {
            buffer.shown = None;
        }
        buffer.spared = false;
        buffer.surface.lock()?;
        Ok(Frame { presenter: self, locked: true })
    }

    /// The surface to paint among the made ones: not shown, not read by the compositor, the
    /// most recently shown.
    fn free_surface(&self) -> Option<usize> {
        let candidates =
            self.buffers.iter().enumerate().filter(|&(index, _)| Some(index) != self.front);
        let free = candidates.filter_map(|(index, buffer)| {
            let buffer = buffer.as_ref()?;
            (!buffer.surface.in_use()).then_some((index, buffer.shown))
        });
        free.max_by_key(|&(_, shown)| shown).map(|(index, _)| index)
    }

    /// Makes a surface in a free slot; [`PresentError::Busy`] when all are made.
    fn new_surface(&mut self) -> Result<usize, PresentError> {
        let index = self.buffers.iter().position(Option::is_none).ok_or(PresentError::Busy)?;
        let surface = Surface::new(self.size, self.color_space.as_deref())?;
        if let Some(slot) = self.buffers.get_mut(index) {
            *slot = Some(Buffer { surface, shown: None, spared: false });
        }
        Ok(index)
    }

    fn back_buffer(&mut self) -> Option<&mut Buffer> {
        self.buffers.get_mut(self.back)?.as_mut()
    }

    /// Frames since the surface being painted was last shown: 0 when it holds no frame.
    fn back_age(&mut self) -> u8 {
        let shown = self.shown;
        let since = self
            .back_buffer()
            .and_then(|buffer| buffer.shown)
            .map(|at| shown.saturating_sub(at).saturating_add(1));
        since.map_or(0, |age| u8::try_from(age).unwrap_or(u8::MAX))
    }

    /// Lets the system discard every surface but the shown one while it waits: a window at
    /// rest holds one frame. A surface the compositor still reads is kept (the system would
    /// discard its pixels under memory pressure while they are on screen); `true` while one is.
    fn spare_others(&mut self) -> bool {
        let front = self.front;
        let mut kept = false;
        for (index, buffer) in self.buffers.iter_mut().enumerate() {
            let Some(buffer) = buffer else { continue };
            if Some(index) == front || buffer.spared {
                continue;
            }
            if buffer.surface.in_use() {
                kept = true;
            } else {
                buffer.surface.spare();
                buffer.spared = true;
            }
        }
        kept
    }
}

impl WindowPresenter for LayerPresenter {
    fn resize(&mut self, width: u32, height: u32) -> Result<(), PresentError> {
        LayerPresenter::resize(self, width, height);
        Ok(())
    }

    fn release(&mut self) {
        LayerPresenter::release(self);
    }

    fn surface_bytes(&self) -> u64 {
        LayerPresenter::surface_bytes(self)
    }

    fn release_spares(&mut self) -> bool {
        self.spare_others()
    }

    fn refresh_interval(&self) -> Option<Duration> {
        let rate = self.layer.screen_frames_per_second()?;
        Some(Duration::from_secs(1) / rate)
    }

    fn present(&mut self, paint: &mut dyn FnMut(Canvas<'_>) -> bool) -> Presented {
        let mut damage = std::mem::take(&mut self.damage);
        damage.clear();
        let presented = match self.next_frame() {
            Err(PresentError::Busy) => Presented::Busy,
            Err(error) => Presented::Failed(error),
            Ok(mut frame) => {
                let age = frame.age();
                let canvas = Canvas { pixels: frame.pixels(), age, damage: &mut damage };
                if !paint(canvas) {
                    Presented::Failed(PresentError::Empty)
                } else if damage.is_empty() {
                    Presented::Unchanged // dropped unpresented: the shown frame stays
                } else {
                    frame.present(&damage);
                    Presented::Shown
                }
            }
        };
        self.damage = damage;
        presented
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
        self.presenter.back_age()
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
        presenter.shown = presenter.shown.saturating_add(1);
        let (back, shown) = (presenter.back, presenter.shown);
        if let Some(buffer) = presenter.back_buffer() {
            buffer.shown = Some(shown);
            buffer.surface.unlock();
        }
        if let Some(buffer) = presenter.buffers.get(back).and_then(Option::as_ref) {
            presenter.layer.show(Some(buffer.surface.object()));
        }
        presenter.front = Some(back);
        let _kept = presenter.spare_others(); // the caller asks `release_spares` again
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
        let _kept = self.presenter.spare_others(); // the caller asks `release_spares` again
    }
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
}
