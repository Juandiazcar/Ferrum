//! One `IOSurface` of 32-bit `BGRA` pixels: created with rows of exactly `width` pixels, locked
//! for the CPU while a frame is painted into it, then handed to Core Animation.

#![allow(unsafe_code, reason = "docs/05 §4: IOSurface calls, each with SAFETY")]

use objc2_core_foundation::{CFDictionary, CFNumber, CFRetained, CFString, CFType};
use objc2_core_graphics::CGColorSpace;
use objc2_io_surface::{
    IOSurfaceLockOptions, IOSurfaceRef, kIOSurfaceBytesPerElement, kIOSurfaceBytesPerRow,
    kIOSurfaceColorSpace, kIOSurfaceHeight, kIOSurfacePixelFormat, kIOSurfaceWidth,
};

use super::PresentError;

/// `kCVPixelFormatType_32BGRA` (`'BGRA'`): the one format Core Animation shows from every
/// `IOSurface`; in memory a little-endian `0xAARRGGBB` word, the layout the renderer paints.
const PIXEL_FORMAT: i64 = 0x4247_5241;
/// Bytes of one pixel.
const BYTES_PER_PIXEL: usize = 4;
/// [`BYTES_PER_PIXEL`] as the `CFNumber` of `kIOSurfaceBytesPerElement`.
const PIXEL_BYTES: i64 = 4;
/// `kIOSurfacePurgeableNonVolatile`, `kIOSurfacePurgeableVolatile` and
/// `kIOSurfacePurgeableEmpty` (a volatile surface whose pixels were discarded).
const NON_VOLATILE: u32 = 0;
const VOLATILE: u32 = 1;
const EMPTY: u32 = 2;
/// The CPU only writes the surface and never reads what the GPU wrote, so locking it skips the
/// GPU's caches (`kIOSurfaceLockAvoidSync`).
const LOCK: IOSurfaceLockOptions = IOSurfaceLockOptions::AvoidSync;

/// Whether a spared surface still holds its pixels.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Kept {
    /// The pixels are as they were painted.
    Kept,
    /// The system discarded them: repaint everything.
    Discarded,
}

/// An `IOSurface` of `width` × `height` pixels.
#[derive(Debug)]
pub(super) struct Surface {
    surface: CFRetained<IOSurfaceRef>,
    pixels: usize,
}

impl Surface {
    /// A surface tagged with `color_space`, its rows exactly `width` pixels apart.
    pub(super) fn new(
        (width, height): (u32, u32),
        color_space: Option<&CGColorSpace>,
    ) -> Result<Self, PresentError> {
        let missing = PresentError::Surface(width, height);
        let (columns, rows) = (usize_from(width), usize_from(height));
        let pixels = columns.checked_mul(rows).ok_or(missing.clone())?;
        let row_bytes = columns.checked_mul(BYTES_PER_PIXEL).ok_or(missing.clone())?;
        let row_number = i64::try_from(row_bytes).map_err(|_| missing.clone())?;
        let numbers = [width.into(), height.into(), PIXEL_BYTES, row_number, PIXEL_FORMAT];
        let values = numbers.map(CFNumber::new_i64);
        // SAFETY: the `kIOSurface*` keys are immutable `CFString` constants of the framework.
        let keys = unsafe {
            [
                kIOSurfaceWidth,
                kIOSurfaceHeight,
                kIOSurfaceBytesPerElement,
                kIOSurfaceBytesPerRow,
                kIOSurfacePixelFormat,
            ]
        };
        let values: [&CFNumber; 5] = values.each_ref().map(|value| &**value);
        let properties = CFDictionary::<CFString, CFNumber>::from_slices(&keys, &values);
        // SAFETY: every key is an `IOSurface` creation property and every value the `CFNumber`
        // that property takes; the dictionary outlives the call.
        let surface =
            unsafe { IOSurfaceRef::new(properties.as_opaque()) }.ok_or(missing.clone())?;
        if surface.bytes_per_row() != row_bytes || surface.alloc_size() < pixels * BYTES_PER_PIXEL {
            return Err(missing);
        }
        if let Some(space) = color_space.and_then(CGColorSpace::property_list) {
            let space: &CFType = &space;
            // SAFETY: `kIOSurfaceColorSpace` takes a color space's property list, which `space` is.
            unsafe { surface.set_value(kIOSurfaceColorSpace, space) };
        }
        Ok(Self { surface, pixels })
    }

    /// Locks the surface for the CPU.
    pub(super) fn lock(&self) -> Result<(), PresentError> {
        // SAFETY: the surface is valid; a null seed pointer asks for no seed.
        let status = unsafe { self.surface.lock(LOCK, std::ptr::null_mut()) };
        if status == 0 { Ok(()) } else { Err(PresentError::Lock(status)) }
    }

    /// Unlocks the surface, which makes what the CPU wrote visible to Core Animation.
    pub(super) fn unlock(&self) {
        // SAFETY: called once for each successful `lock`, as `Frame` guarantees. Unlocking a
        // locked surface cannot fail; its status carries nothing to act on.
        let _status = unsafe { self.surface.unlock(LOCK, std::ptr::null_mut()) };
    }

    /// The pixels, row after row. Only while locked (the caller, `Frame`, holds the lock).
    pub(super) fn pixels_mut(&mut self) -> &mut [u32] {
        let base = self.surface.base_address().cast::<u32>();
        // SAFETY: the surface holds at least `pixels` 4-byte pixels (checked in `new`) from its
        // page-aligned base address; it is locked for the CPU while the slice lives (`&mut self`
        // is borrowed by the locked `Frame`), and nothing else in the process writes it.
        unsafe { std::slice::from_raw_parts_mut(base.as_ptr(), self.pixels) }
    }

    /// Whether the compositor still reads the surface (`IOSurfaceIsInUse`): it must not be
    /// written then.
    pub(super) fn in_use(&self) -> bool {
        self.surface.is_in_use()
    }

    /// Lets the system discard the pixels while the surface waits (`Volatile`): a volatile
    /// surface does not count in the process's memory.
    pub(super) fn spare(&self) {
        let mut old = 0;
        // SAFETY: the surface is valid and `old` a live `u32`. A failure leaves the surface
        // non-volatile, which only costs memory.
        let _status = unsafe { self.surface.set_purgeable(VOLATILE, &raw mut old) };
    }

    /// Makes the pixels needed again; [`Kept::Discarded`] when the system discarded them.
    pub(super) fn keep(&self) -> Kept {
        let mut old = NON_VOLATILE;
        // SAFETY: the surface is valid and `old` a live `u32`. A failure leaves the state as it
        // was, which `old` then reports.
        let _status = unsafe { self.surface.set_purgeable(NON_VOLATILE, &raw mut old) };
        if old == EMPTY { Kept::Discarded } else { Kept::Kept }
    }

    /// Bytes the surface takes.
    pub(super) fn bytes(&self) -> u64 {
        u64::try_from(self.surface.alloc_size()).unwrap_or(u64::MAX)
    }

    /// The surface as Core Animation takes it (`CALayer.contents`).
    pub(super) fn object(&self) -> &IOSurfaceRef {
        &self.surface
    }
}

fn usize_from(value: u32) -> usize {
    usize::try_from(value).unwrap_or(usize::MAX)
}
