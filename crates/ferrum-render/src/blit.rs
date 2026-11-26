//! Blit kernels: blend a row of glyph coverage, or of premultiplied color pixels, into a row of
//! the target. The only module of the crate where `unsafe` is allowed (`docs/05` §4), for the
//! SIMD loads and stores and for calling a kernel whose CPU feature was detected at run time.
//!
//! Every kernel computes exactly what the scalar one does: per channel
//! `round((src × a + dst × (255 − a)) / 255)` for coverage `a` (one `a` per pixel for grayscale
//! text, one per channel for LCD text), and
//! `min(255, src + round(dst × (255 − α) / 255))` for a premultiplied source of alpha `α`, with the
//! division done as `(t + 128 + ((t + 128) >> 8)) >> 8`, which is exact for every `t ≤ 255²`. The
//! top byte of every written pixel is zero; target pixels are expected to have a zero top byte
//! already (everything `ferrum-render` writes has), and zero coverage leaves a pixel as it is.
//! Tests compare every available kernel with the scalar one on random rows.

#[cfg(target_arch = "aarch64")]
mod neon;
#[cfg(target_arch = "x86_64")]
mod x86;

/// Mask of the three color channels of a target pixel (`0x00RRGGBB`).
const RGB_MASK: u32 = 0x00FF_FFFF;

/// Glyph rows are stored padded to a multiple of this many pixels (zero coverage), the step of
/// the widest kernels (AVX2, NEON), so narrow glyphs are blended in whole SIMD steps.
pub(crate) const ROW_ALIGN: u32 = 8;

/// A rectangle to blend: `rows` rows of `width` pixels; consecutive rows are `dst_stride`
/// pixels apart in the target and `src_stride` apart in the source.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Shape {
    pub(crate) width: usize,
    pub(crate) rows: usize,
    pub(crate) dst_stride: usize,
    pub(crate) src_stride: usize,
}

/// Calls `blend` on every row of `shape` (rows that do not fit either buffer are skipped).
// perf: `render_repaint/*` — inlined into each kernel so the row loop runs with its CPU features
// and the row function is inlined into it.
#[allow(clippy::inline_always, reason = "see the perf comment: inlining is what this is for")]
#[inline(always)]
fn for_each_row<T>(
    dst: &mut [u32],
    src: &[T],
    shape: Shape,
    mut blend: impl FnMut(&mut [u32], &[T]),
) {
    if shape.dst_stride == 0 || shape.src_stride == 0 {
        return;
    }
    let rows = dst.chunks_mut(shape.dst_stride).zip(src.chunks(shape.src_stride)).take(shape.rows);
    for (dst, src) in rows {
        if let (Some(dst), Some(src)) = (dst.get_mut(..shape.width), src.get(..shape.width)) {
            blend(dst, src);
        }
    }
}

/// A set of blit kernels for this CPU.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Kernel {
    /// Portable code.
    #[cfg_attr(
        any(target_arch = "x86_64", target_arch = "aarch64"),
        allow(dead_code, reason = "built by the equivalence tests; these CPUs always get SIMD")
    )]
    Scalar,
    /// SSE2, 4 pixels per step (always present on `x86_64`).
    #[cfg(target_arch = "x86_64")]
    Sse2,
    /// AVX2, 8 pixels per step. Only built by [`Kernel::detect`] after a run-time check.
    #[cfg(target_arch = "x86_64")]
    Avx2,
    /// NEON, 8 pixels per step (always present on `aarch64`).
    #[cfg(target_arch = "aarch64")]
    Neon,
}

impl Kernel {
    /// The fastest kernel this CPU runs.
    pub(crate) fn detect() -> Self {
        #[cfg(target_arch = "x86_64")]
        {
            if std::arch::is_x86_feature_detected!("avx2") { Self::Avx2 } else { Self::Sse2 }
        }
        #[cfg(target_arch = "aarch64")]
        {
            Self::Neon
        }
        #[cfg(not(any(target_arch = "x86_64", target_arch = "aarch64")))]
        {
            Self::Scalar
        }
    }

    /// Every kernel this CPU runs, scalar first.
    #[cfg(test)]
    pub(crate) fn available() -> Vec<Self> {
        let mut kernels = vec![Self::Scalar];
        #[cfg(target_arch = "x86_64")]
        kernels.push(Self::Sse2);
        if Self::detect() != Self::Scalar && !kernels.contains(&Self::detect()) {
            kernels.push(Self::detect());
        }
        kernels
    }

    /// Blends `color` into `dst` with the coverage of `mask` (as many pixels as the shorter of
    /// the two).
    #[cfg(test)]
    pub(crate) fn blend_mask(self, dst: &mut [u32], mask: &[u8], color: u32) {
        let color = color & RGB_MASK;
        match self {
            Self::Scalar => blend_mask_scalar(dst, mask, color),
            #[cfg(target_arch = "x86_64")]
            // SAFETY: SSE2 is part of the `x86_64` baseline, so every such CPU runs it.
            Self::Sse2 => unsafe { x86::blend_mask_sse2(dst, mask, color) },
            #[cfg(target_arch = "x86_64")]
            // SAFETY: `Avx2` is only constructed by `detect` after `is_x86_feature_detected!`
            // reported AVX2, so the CPU executes the function's instructions.
            Self::Avx2 => unsafe { x86::blend_mask_avx2(dst, mask, color) },
            #[cfg(target_arch = "aarch64")]
            // SAFETY: NEON is part of the `aarch64` baseline, so every such CPU runs it.
            Self::Neon => unsafe { neon::blend_mask(dst, mask, color) },
        }
    }

    /// Blends `color` into `dst` with the per-channel coverage of `coverage` (`0x00RRGGBB`, LCD
    /// text; as many pixels as the shorter of the two).
    #[cfg(test)]
    pub(crate) fn blend_subpixel(self, dst: &mut [u32], coverage: &[u32], color: u32) {
        let color = color & RGB_MASK;
        match self {
            Self::Scalar => blend_subpixel_scalar(dst, coverage, color),
            #[cfg(target_arch = "x86_64")]
            // SAFETY: SSE2 is part of the `x86_64` baseline.
            Self::Sse2 => unsafe { x86::blend_subpixel_sse2(dst, coverage, color) },
            #[cfg(target_arch = "x86_64")]
            // SAFETY: as in `blend_mask`, `Avx2` exists only when the CPU has AVX2.
            Self::Avx2 => unsafe { x86::blend_subpixel_avx2(dst, coverage, color) },
            #[cfg(target_arch = "aarch64")]
            // SAFETY: NEON is part of the `aarch64` baseline.
            Self::Neon => unsafe { neon::blend_subpixel(dst, coverage, color) },
        }
    }

    /// Composites premultiplied `0xAARRGGBB` pixels of `src` over `dst` (as many as the shorter
    /// of the two).
    #[cfg(test)]
    pub(crate) fn blend_color(self, dst: &mut [u32], src: &[u32]) {
        match self {
            Self::Scalar => blend_color_scalar(dst, src),
            #[cfg(target_arch = "x86_64")]
            // SAFETY: SSE2 is part of the `x86_64` baseline.
            Self::Sse2 => unsafe { x86::blend_color_sse2(dst, src) },
            #[cfg(target_arch = "x86_64")]
            // SAFETY: as in `blend_mask`, `Avx2` exists only when the CPU has AVX2.
            Self::Avx2 => unsafe { x86::blend_color_avx2(dst, src) },
            #[cfg(target_arch = "aarch64")]
            // SAFETY: NEON is part of the `aarch64` baseline.
            Self::Neon => unsafe { neon::blend_color(dst, src) },
        }
    }
    /// [`Kernel::blend_mask`] over the rows of `shape`; `dst` starts at the rectangle's
    /// top-left pixel.
    pub(crate) fn blend_mask_rect(self, dst: &mut [u32], mask: &[u8], color: u32, shape: Shape) {
        let color = color & RGB_MASK;
        match self {
            Self::Scalar => for_each_row(dst, mask, shape, |d, m| blend_mask_scalar(d, m, color)),
            #[cfg(target_arch = "x86_64")]
            // SAFETY: SSE2 is part of the `x86_64` baseline.
            Self::Sse2 => unsafe { x86::blend_mask_rect_sse2(dst, mask, color, shape) },
            #[cfg(target_arch = "x86_64")]
            // SAFETY: `Avx2` exists only when the CPU has AVX2 (see `detect`).
            Self::Avx2 => unsafe { x86::blend_mask_rect_avx2(dst, mask, color, shape) },
            #[cfg(target_arch = "aarch64")]
            // SAFETY: NEON is part of the `aarch64` baseline.
            Self::Neon => unsafe { neon::blend_mask_rect(dst, mask, color, shape) },
        }
    }

    /// [`Kernel::blend_subpixel`] over the rows of `shape`; `dst` starts at the rectangle's
    /// top-left pixel.
    pub(crate) fn blend_subpixel_rect(
        self,
        dst: &mut [u32],
        coverage: &[u32],
        color: u32,
        shape: Shape,
    ) {
        let color = color & RGB_MASK;
        match self {
            Self::Scalar => {
                for_each_row(dst, coverage, shape, |d, c| blend_subpixel_scalar(d, c, color));
            }
            #[cfg(target_arch = "x86_64")]
            // SAFETY: SSE2 is part of the `x86_64` baseline.
            Self::Sse2 => unsafe { x86::blend_subpixel_rect_sse2(dst, coverage, color, shape) },
            #[cfg(target_arch = "x86_64")]
            // SAFETY: `Avx2` exists only when the CPU has AVX2 (see `detect`).
            Self::Avx2 => unsafe { x86::blend_subpixel_rect_avx2(dst, coverage, color, shape) },
            #[cfg(target_arch = "aarch64")]
            // SAFETY: NEON is part of the `aarch64` baseline.
            Self::Neon => unsafe { neon::blend_subpixel_rect(dst, coverage, color, shape) },
        }
    }

    /// [`Kernel::blend_color`] over the rows of `shape`; `dst` starts at the rectangle's
    /// top-left pixel.
    pub(crate) fn blend_color_rect(self, dst: &mut [u32], src: &[u32], shape: Shape) {
        match self {
            Self::Scalar => for_each_row(dst, src, shape, blend_color_scalar),
            #[cfg(target_arch = "x86_64")]
            // SAFETY: SSE2 is part of the `x86_64` baseline.
            Self::Sse2 => unsafe { x86::blend_color_rect_sse2(dst, src, shape) },
            #[cfg(target_arch = "x86_64")]
            // SAFETY: `Avx2` exists only when the CPU has AVX2 (see `detect`).
            Self::Avx2 => unsafe { x86::blend_color_rect_avx2(dst, src, shape) },
            #[cfg(target_arch = "aarch64")]
            // SAFETY: NEON is part of the `aarch64` baseline.
            Self::Neon => unsafe { neon::blend_color_rect(dst, src, shape) },
        }
    }
}

/// `round(t / 255)` for `t ≤ 255 × 255`.
const fn div255(t: u32) -> u32 {
    let t = t + 128;
    (t + (t >> 8)) >> 8
}

/// One pixel of [`Kernel::blend_mask`].
pub(crate) fn blend_mask_pixel(dst: u32, color: u32, coverage: u8) -> u32 {
    let a = u32::from(coverage);
    let mut out = 0;
    for shift in [0, 8, 16] {
        let s = (color >> shift) & 0xFF;
        let d = (dst >> shift) & 0xFF;
        out |= div255(s * a + d * (255 - a)) << shift;
    }
    out
}

/// One pixel of [`Kernel::blend_subpixel`].
pub(crate) fn blend_subpixel_pixel(dst: u32, color: u32, coverage: u32) -> u32 {
    let mut out = 0;
    for shift in [0, 8, 16] {
        let a = (coverage >> shift) & 0xFF;
        let s = (color >> shift) & 0xFF;
        let d = (dst >> shift) & 0xFF;
        out |= div255(s * a + d * (255 - a)) << shift;
    }
    out
}

pub(crate) fn blend_subpixel_scalar(dst: &mut [u32], coverage: &[u32], color: u32) {
    for (pixel, &cover) in dst.iter_mut().zip(coverage) {
        if cover & RGB_MASK != 0 {
            *pixel = blend_subpixel_pixel(*pixel, color, cover);
        }
    }
}

/// One pixel of [`Kernel::blend_color`].
pub(crate) fn blend_color_pixel(dst: u32, src: u32) -> u32 {
    let inverse = 255 - (src >> 24);
    let mut out = 0;
    for shift in [0, 8, 16] {
        let s = (src >> shift) & 0xFF;
        let d = (dst >> shift) & 0xFF;
        out |= (s + div255(d * inverse)).min(255) << shift;
    }
    out
}

pub(crate) fn blend_mask_scalar(dst: &mut [u32], mask: &[u8], color: u32) {
    for (pixel, &coverage) in dst.iter_mut().zip(mask) {
        match coverage {
            0 => {}
            255 => *pixel = color,
            _ => *pixel = blend_mask_pixel(*pixel, color, coverage),
        }
    }
}

pub(crate) fn blend_color_scalar(dst: &mut [u32], src: &[u32]) {
    for (pixel, &source) in dst.iter_mut().zip(src) {
        *pixel = blend_color_pixel(*pixel, source);
    }
}

#[cfg(test)]
mod tests;
