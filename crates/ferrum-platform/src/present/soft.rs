//! The Linux and Windows presenter: `softbuffer`'s buffers (`docs/02` §6), presented with their
//! damage. `softbuffer` hands out the buffer it may write next.

use std::num::NonZeroU32;

use raw_window_handle::{HasDisplayHandle, HasWindowHandle, RawDisplayHandle};
use softbuffer::{Context, Surface};

use super::{Canvas, PresentError, Presented, Region, WindowPresenter};

/// Bytes of one 32-bit pixel.
const BYTES_PER_PIXEL: u64 = 4;
/// Frames presented through one X11 connection wrapper before a new one replaces it.
/// `softbuffer` 0.4.8 drops the cookie of the request that ends each X11 present, and `x11rb`
/// 0.13 keeps 8 bytes for each dropped cookie until that wrapper is polled for events, which
/// `softbuffer` never does: 1.7 MB per hour at 60 fps (`AC-MEM-05`). This many frames hold
/// 64 KiB, and the full repaint of the new buffer comes at most once in two minutes at 60 fps.
const X11_FRAMES_PER_CONTEXT: u32 = 8_192;

/// A window's `softbuffer` surface, made when the window shows.
pub(super) struct SoftPresenter<W> {
    context: Context<W>,
    window: W,
    surface: Option<Surface<W, W>>,
    size: (u32, u32),
    damage: Vec<Region>,
    rects: Vec<softbuffer::Rect>,
    /// Frames shown since `context` was made, or since its renewal was last due.
    frames: u32,
}

impl<W: HasWindowHandle + HasDisplayHandle + Clone> SoftPresenter<W> {
    /// The presenter of `window`, with no buffers yet.
    pub(super) fn new(window: W) -> Result<Self, PresentError> {
        let context = Context::new(window.clone()).map_err(|error| backend(&error))?;
        let (damage, rects) = (Vec::new(), Vec::new());
        Ok(Self { context, window, surface: None, size: (0, 0), damage, rects, frames: 0 })
    }

    /// Replaces the context and the surface once their frames are used up ([`renewal_due`], X11
    /// only). When that fails, both stay in use for as many frames again.
    fn renew_x11(&mut self) {
        if self.surface.is_none() || !renewal_due(&mut self.frames) || !is_x11(&self.window) {
            return;
        }
        // Ignored: the present ones still work, and this frame may be the last for a while.
        let _kept = self.replace_context();
    }

    fn replace_context(&mut self) -> Result<(), PresentError> {
        let (Some(columns), Some(rows)) =
            (NonZeroU32::new(self.size.0), NonZeroU32::new(self.size.1))
        else {
            return Ok(());
        };
        let context = Context::new(self.window.clone()).map_err(|error| backend(&error))?;
        let mut surface =
            Surface::new(&context, self.window.clone()).map_err(|error| backend(&error))?;
        surface.resize(columns, rows).map_err(|error| backend(&error))?;
        (self.surface, self.context) = (Some(surface), context);
        Ok(())
    }

    /// Paints the buffer with `paint` and presents the damage.
    fn paint_and_present(&mut self, paint: &mut dyn FnMut(Canvas<'_>) -> bool) -> Presented {
        self.renew_x11();
        let Some(surface) = &mut self.surface else {
            return Presented::Failed(PresentError::Empty);
        };
        let mut buffer = match surface.buffer_mut() {
            Ok(buffer) => buffer,
            Err(error) => return Presented::Failed(backend(&error)),
        };
        self.damage.clear();
        let age = buffer.age();
        if !paint(Canvas { pixels: &mut buffer, age, damage: &mut self.damage }) {
            return Presented::Failed(PresentError::Empty);
        }
        self.rects.clear();
        self.rects.extend(self.damage.iter().filter_map(|region| to_softbuffer(*region)));
        if self.rects.is_empty() {
            return Presented::Unchanged; // nothing changed: the buffer is not presented
        }
        match buffer.present_with_damage(&self.rects) {
            Ok(()) => {
                self.frames = self.frames.saturating_add(1);
                Presented::Shown
            }
            Err(error) => Presented::Failed(backend(&error)),
        }
    }
}

impl<W: HasWindowHandle + HasDisplayHandle + Clone> WindowPresenter for SoftPresenter<W> {
    fn resize(&mut self, width: u32, height: u32) -> Result<(), PresentError> {
        let (Some(columns), Some(rows)) = (NonZeroU32::new(width), NonZeroU32::new(height)) else {
            self.release();
            return Ok(());
        };
        if self.surface.is_none() {
            self.surface = Some(
                Surface::new(&self.context, self.window.clone())
                    .map_err(|error| backend(&error))?,
            );
        }
        let Some(surface) = &mut self.surface else { return Err(PresentError::Empty) };
        surface.resize(columns, rows).map_err(|error| backend(&error))?;
        self.size = (width, height);
        Ok(())
    }

    fn release(&mut self) {
        self.surface = None;
        self.size = (0, 0);
    }

    fn surface_bytes(&self) -> u64 {
        if self.surface.is_none() {
            return 0;
        }
        u64::from(self.size.0) * u64::from(self.size.1) * BYTES_PER_PIXEL
    }

    fn present(&mut self, paint: &mut dyn FnMut(Canvas<'_>) -> bool) -> Presented {
        self.paint_and_present(paint)
    }
}

/// Whether `frames` reached [`X11_FRAMES_PER_CONTEXT`]; the count then starts again.
fn renewal_due(frames: &mut u32) -> bool {
    let is_due = *frames >= X11_FRAMES_PER_CONTEXT;
    if is_due {
        *frames = 0;
    }
    is_due
}

fn is_x11(window: &impl HasDisplayHandle) -> bool {
    window.display_handle().is_ok_and(|display| {
        matches!(display.as_raw(), RawDisplayHandle::Xlib(_) | RawDisplayHandle::Xcb(_))
    })
}

fn backend(error: &softbuffer::SoftBufferError) -> PresentError {
    PresentError::Backend(error.to_string())
}

fn to_softbuffer(region: Region) -> Option<softbuffer::Rect> {
    Some(softbuffer::Rect {
        x: region.x,
        y: region.y,
        width: NonZeroU32::new(region.width)?,
        height: NonZeroU32::new(region.height)?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_context_is_renewed_once_its_frames_are_used_up() {
        let mut frames = X11_FRAMES_PER_CONTEXT - 1;
        assert!(!renewal_due(&mut frames), "not one frame early");
        frames += 1;
        assert!(renewal_due(&mut frames));
        assert_eq!(frames, 0, "the count starts again, also when the renewal then fails");
        assert!(!renewal_due(&mut frames));
    }
}
