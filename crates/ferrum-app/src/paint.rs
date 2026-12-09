//! Presenting a frame (`docs/02` §6): the window's `softbuffer` surface is painted in place (no
//! intermediate pixmap, `docs/03` §5) and presented with the damage rectangles the UI returns.
//! The surface is released while the window is minimized or fully covered and created again when
//! it shows (`docs/03` §5 mitigation 4).

use std::num::NonZeroU32;
use std::sync::Arc;
use std::time::Instant;

use ferrum_render::{Glyphs, Rect, Target};
use ferrum_ui::WindowView;
use softbuffer::{Context, Surface};
use winit::window::Window;

/// Most damage rectangles passed to the compositor; past it the frame presents their union
/// (one rectangle per region and per changed terminal row is the usual count).
const MAX_DAMAGE_RECTS: usize = 64;
/// Bytes of one 32-bit pixel.
const BYTES_PER_PIXEL: u64 = 4;

/// A window's pixel surface.
pub(crate) struct Presenter {
    context: Context<Arc<Window>>,
    window: Arc<Window>,
    surface: Option<Surface<Arc<Window>, Arc<Window>>>,
    size: (u32, u32),
    damage: Vec<softbuffer::Rect>,
    /// A copy of the next presented frame was asked for (the test script's `snapshot`).
    capture: Option<Vec<u32>>,
    /// When the last [`present`](Self::present) painted its frame into the buffer, ready to
    /// present (`docs/03` §4: keystroke to frame-ready, without the compositor's part); `None`
    /// when it painted nothing (no surface: a covered or minimized window).
    pub(crate) painted_at: Option<Instant>,
}

impl Presenter {
    /// The surface of `window`.
    ///
    /// # Errors
    /// The `softbuffer` error of creating the context or the surface.
    pub(crate) fn new(window: &Arc<Window>) -> Result<Self, softbuffer::SoftBufferError> {
        let context = Context::new(Arc::clone(window))?;
        Ok(Self {
            context,
            window: Arc::clone(window),
            surface: None,
            size: (0, 0),
            damage: Vec::new(),
            capture: None,
            painted_at: None,
        })
    }

    /// Sizes the buffers to the window, creating the surface when it was released; a zero-sized
    /// (minimized) window releases it.
    pub(crate) fn resize(&mut self, size: (u32, u32)) {
        let (Some(width), Some(height)) = (NonZeroU32::new(size.0), NonZeroU32::new(size.1)) else {
            self.release();
            return;
        };
        if self.surface.is_none() {
            match Surface::new(&self.context, Arc::clone(&self.window)) {
                Ok(surface) => self.surface = Some(surface),
                Err(error) => return tracing::warn!(%error, "no window surface"),
            }
        }
        let Some(surface) = &mut self.surface else { return };
        match surface.resize(width, height) {
            Ok(()) => self.size = size,
            Err(error) => tracing::warn!(%error, "the window surface could not be resized"),
        }
    }

    /// Frees the window's buffers (minimized or covered); the next [`resize`](Self::resize)
    /// creates them again.
    pub(crate) fn release(&mut self) {
        self.surface = None;
        self.size = (0, 0);
    }

    /// Copies the next frame's pixels; [`take_capture`](Self::take_capture) returns them.
    pub(crate) fn capture_next(&mut self) {
        self.capture = Some(Vec::new());
    }

    /// The captured frame (`width`, `height`, pixels as `0RGB`), once painted.
    pub(crate) fn take_capture(&mut self) -> Option<(u32, u32, Vec<u32>)> {
        if self.capture.as_ref().is_none_or(Vec::is_empty) {
            return None;
        }
        let pixels = self.capture.take()?;
        Some((self.size.0, self.size.1, pixels))
    }

    /// Bytes of the surface's buffers as the process holds them: one buffer of the window's
    /// pixels (`docs/03` §1 reports the window surface on its own line).
    pub(crate) fn surface_bytes(&self) -> u64 {
        u64::from(self.size.0) * u64::from(self.size.1) * BYTES_PER_PIXEL
    }

    /// Paints `view` into the next buffer and presents the damage.
    pub(crate) fn present(&mut self, view: &mut WindowView, glyphs: &mut Glyphs) {
        self.painted_at = None;
        let (width, height) = self.size;
        let Some(surface) = self.surface.as_mut().filter(|_| width > 0 && height > 0) else {
            return;
        };
        let mut buffer = match surface.buffer_mut() {
            Ok(buffer) => buffer,
            Err(error) => return tracing::warn!(%error, "no window buffer"),
        };
        let age = buffer.age();
        let Ok(mut target) = Target::new(&mut buffer, width, height) else { return };
        let damage = view.paint(glyphs, &mut target, age);
        self.painted_at = Some(Instant::now());
        self.damage.clear();
        if damage.len() > MAX_DAMAGE_RECTS {
            let union = damage.iter().fold(Rect::default(), |all, rect| {
                if all.is_empty() { *rect } else { all.union(rect) }
            });
            self.damage.extend(to_softbuffer(union));
        } else {
            self.damage.extend(damage.iter().filter_map(|rect| to_softbuffer(*rect)));
        }
        if let Some(pixels) = &mut self.capture
            && pixels.is_empty()
        {
            pixels.extend_from_slice(&buffer);
        }
        if self.damage.is_empty() {
            return; // nothing changed: the buffer is not presented
        }
        if let Err(error) = buffer.present_with_damage(&self.damage) {
            tracing::warn!(%error, "the frame could not be presented");
        }
    }
}

fn to_softbuffer(rect: Rect) -> Option<softbuffer::Rect> {
    Some(softbuffer::Rect {
        x: rect.x,
        y: rect.y,
        width: NonZeroU32::new(rect.width)?,
        height: NonZeroU32::new(rect.height)?,
    })
}
