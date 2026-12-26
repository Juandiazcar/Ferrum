//! The window presenter (`docs/02` §6): the window's pixel buffer, painted in place and presented
//! with its damage, behind the [`WindowPresenter`] trait. `softbuffer` on Linux and Windows; on
//! macOS an opaque `CALayer` showing an `IOSurface`, up to 3 (`docs/11` §3, ADR 0029).
//!
//! A presenter paints only into a buffer the compositor is not reading: when none is free,
//! [`WindowPresenter::present`] paints nothing and answers [`Presented::Busy`], and the caller
//! asks for the frame again one [`WindowPresenter::refresh_interval`] later.

use std::time::Duration;

use raw_window_handle::{HasDisplayHandle, HasWindowHandle};

#[cfg(target_os = "macos")]
mod layer;
#[cfg(target_os = "macos")]
pub mod macos;
#[cfg(not(target_os = "macos"))]
mod soft;
#[cfg(target_os = "macos")]
mod surface;

/// Why a presenter cannot show a frame.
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
    /// No buffer of that size could be made (width, height).
    #[error("no window buffer of {0}×{1} pixels")]
    Surface(u32, u32),
    /// The surface could not be locked (the `IOReturn`).
    #[error("the IOSurface could not be locked ({0})")]
    Lock(i32),
    /// The presenter has no size (released, or sized 0).
    #[error("the window presenter has no size")]
    Empty,
    /// The compositor still reads the buffer to paint: nothing was painted.
    #[error("the window buffer is still in use by the compositor")]
    Busy,
    /// The platform's presentation library failed (its message).
    #[error("the window buffer failed: {0}")]
    Backend(String),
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

/// The buffer a frame is painted into.
#[derive(Debug)]
pub struct Canvas<'a> {
    /// The pixels as `0RGB` words, rows of exactly the frame's width.
    pub pixels: &'a mut [u32],
    /// Frames since this buffer was last presented: 0 when it holds no frame (repaint all).
    pub age: u8,
    /// Filled by the painter: every rectangle it painted (empty: nothing to present).
    pub damage: &'a mut Vec<Region>,
}

/// What [`WindowPresenter::present`] did.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Presented {
    /// The frame was painted and shown.
    Shown,
    /// The frame was painted with no damage: nothing was shown.
    Unchanged,
    /// The buffer to paint is still in use by the compositor: nothing was painted; ask again at
    /// the next display refresh.
    Busy,
    /// No frame: no size, or the platform failed.
    Failed(PresentError),
}

/// A window's pixel buffer (`docs/02` §6).
pub trait WindowPresenter {
    /// Frames of `width` × `height` pixels from now on (a new size or scale).
    ///
    /// # Errors
    /// The buffer could not be sized.
    fn resize(&mut self, width: u32, height: u32) -> Result<(), PresentError>;

    /// Frees the buffers (a minimized or covered window); the next resize sizes them again.
    fn release(&mut self);

    /// Bytes of the buffers that count in the process's memory now.
    fn surface_bytes(&self) -> u64;

    /// How long after a [`Presented::Busy`] the frame may be asked again: the display's refresh
    /// interval; `None` when the platform does not tell (the caller asks the window's monitor).
    fn refresh_interval(&self) -> Option<Duration> {
        None
    }

    /// Lets the system discard the spare buffers the compositor no longer reads; `true` while
    /// one is still read and kept: ask again one [`refresh_interval`](Self::refresh_interval)
    /// later. A spare buffer the compositor reads is never made discardable.
    fn release_spares(&mut self) -> bool {
        false
    }

    /// Paints the next buffer with `paint` (which returns `false` when it could not paint) and
    /// presents its damage; a buffer the compositor still reads is not painted
    /// ([`Presented::Busy`]).
    fn present(&mut self, paint: &mut dyn FnMut(Canvas<'_>) -> bool) -> Presented;
}

/// The presenter of `window` on this platform, with no size yet.
///
/// # Errors
/// The platform cannot present into `window` (on macOS: not an `AppKit` view, no layer, or not
/// the main thread).
pub fn window_presenter<W>(window: W) -> Result<Box<dyn WindowPresenter>, PresentError>
where
    W: HasWindowHandle + HasDisplayHandle + Clone + 'static,
{
    #[cfg(target_os = "macos")]
    let presenter = macos::LayerPresenter::new(&window)?;
    #[cfg(not(target_os = "macos"))]
    let presenter = soft::SoftPresenter::new(window)?;
    Ok(Box::new(presenter))
}
