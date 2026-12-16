//! The Linux and Windows presenter: `softbuffer`'s buffers (`docs/02` §6), presented with their
//! damage. `softbuffer` hands out the buffer it may write next.

use std::num::NonZeroU32;

use raw_window_handle::{HasDisplayHandle, HasWindowHandle};
use softbuffer::{Context, Surface};

use super::{Canvas, PresentError, Presented, Region, WindowPresenter};

/// Bytes of one 32-bit pixel.
const BYTES_PER_PIXEL: u64 = 4;

/// A window's `softbuffer` surface, made when the window shows.
pub(super) struct SoftPresenter<W> {
    context: Context<W>,
    window: W,
    surface: Option<Surface<W, W>>,
    size: (u32, u32),
    damage: Vec<Region>,
    rects: Vec<softbuffer::Rect>,
}

impl<W: HasWindowHandle + HasDisplayHandle + Clone> SoftPresenter<W> {
    /// The presenter of `window`, with no buffers yet.
    pub(super) fn new(window: W) -> Result<Self, PresentError> {
        let context = Context::new(window.clone()).map_err(|error| backend(&error))?;
        let (damage, rects) = (Vec::new(), Vec::new());
        Ok(Self { context, window, surface: None, size: (0, 0), damage, rects })
    }

    /// Paints the buffer with `paint` and presents the damage.
    fn paint_and_present(&mut self, paint: &mut dyn FnMut(Canvas<'_>) -> bool) -> Presented {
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
            Ok(()) => Presented::Shown,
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
