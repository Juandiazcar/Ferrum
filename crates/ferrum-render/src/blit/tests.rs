use super::*;

/// xorshift64: deterministic test input without a dependency.
struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }

    fn pixel(&mut self) -> u32 {
        let [a, b, c, d, ..] = self.next().to_le_bytes();
        u32::from_le_bytes([a, b, c, d])
    }

    fn byte(&mut self) -> u8 {
        self.next().to_le_bytes()[0]
    }

    /// A coverage byte biased to the 0 and 255 fast paths half of the time.
    fn coverage(&mut self) -> u8 {
        match self.next() % 4 {
            0 => 0,
            1 => 255,
            _ => self.byte(),
        }
    }

    fn premultiplied(&mut self) -> u32 {
        let alpha = u32::from(self.coverage());
        let channel = |rng: &mut Self| div255(u32::from(rng.byte()) * alpha);
        alpha << 24 | channel(self) << 16 | channel(self) << 8 | channel(self)
    }
}

#[test]
fn division_by_255_is_exact() {
    for t in 0..=255 * 255 {
        assert_eq!(div255(t), (t * 2 + 255) / 510, "{t}");
    }
}

#[test]
fn subpixel_coverage_blends_each_channel_by_itself() {
    assert_eq!(blend_subpixel_pixel(0x0000_0000, 0x00FF_FFFF, 0x00FF_0080), 0x00FF_0080);
    assert_eq!(blend_subpixel_pixel(0x0012_3456, 0x00AB_CDEF, 0), 0x0012_3456);
}

#[test]
fn full_and_zero_coverage_and_alpha_are_exact() {
    assert_eq!(blend_mask_pixel(0x0012_3456, 0x00AB_CDEF, 255), 0x00AB_CDEF);
    assert_eq!(blend_mask_pixel(0x0012_3456, 0x00AB_CDEF, 0), 0x0012_3456);
    assert_eq!(blend_color_pixel(0x0012_3456, 0xFFAB_CDEF), 0x00AB_CDEF);
    assert_eq!(blend_color_pixel(0x0012_3456, 0), 0x0012_3456);
}

#[test]
fn every_kernel_equals_the_scalar_one() {
    let mut rng = Rng(0x9E37_79B9_7F4A_7C15);
    let kernels = Kernel::available();
    assert!(kernels.contains(&Kernel::detect()));
    for len in (0..70).chain([255, 1024]) {
        let dst: Vec<u32> = (0..len).map(|_| rng.pixel() & RGB_MASK).collect();
        let mask: Vec<u8> = (0..len).map(|_| rng.coverage()).collect();
        let src: Vec<u32> = (0..len).map(|_| rng.premultiplied()).collect();
        let subpixel: Vec<u32> = (0..len)
            .map(|_| u32::from_be_bytes([0, rng.coverage(), rng.coverage(), rng.coverage()]))
            .collect();
        let color = rng.pixel();
        let mut expected_mask = dst.clone();
        blend_mask_scalar(&mut expected_mask, &mask, color & RGB_MASK);
        let mut expected_color = dst.clone();
        blend_color_scalar(&mut expected_color, &src);
        let mut expected_subpixel = dst.clone();
        blend_subpixel_scalar(&mut expected_subpixel, &subpixel, color & RGB_MASK);
        for &kernel in &kernels {
            let mut out = dst.clone();
            kernel.blend_mask(&mut out, &mask, color);
            assert_eq!(out, expected_mask, "{kernel:?} mask, {len} pixels");
            let mut out = dst.clone();
            kernel.blend_color(&mut out, &src);
            assert_eq!(out, expected_color, "{kernel:?} color, {len} pixels");
            let mut out = dst.clone();
            kernel.blend_subpixel(&mut out, &subpixel, color);
            assert_eq!(out, expected_subpixel, "{kernel:?} subpixel, {len} pixels");
        }
    }
}

#[test]
fn rectangles_blend_every_row_with_its_strides() {
    let shape = Shape { width: 9, rows: 3, dst_stride: 20, src_stride: 16 };
    let mask: Vec<u8> = (0..48).map(|i| if i % 16 < 9 { 200 } else { 7 }).collect();
    let lcd: Vec<u32> =
        (0..48).map(|i| if i % 16 < 9 { 0x0020_80C0 } else { 0x0007_0707 }).collect();
    let src: Vec<u32> =
        (0..48).map(|i| if i % 16 < 9 { 0xC080_4020 } else { 0xFF00_0000 }).collect();
    let base = 0x0010_2030;
    for kernel in Kernel::available() {
        let check = |dst: &[u32], inside: u32| {
            for (i, &pixel) in dst.iter().enumerate() {
                let expected = if i % 20 < 9 { inside } else { base };
                assert_eq!(pixel, expected, "{kernel:?} {i}");
            }
        };
        let mut dst = vec![base; 60];
        kernel.blend_mask_rect(&mut dst, &mask, 0x00FF_FFFF, shape);
        check(&dst, blend_mask_pixel(base, 0x00FF_FFFF, 200));
        let mut dst = vec![base; 60];
        kernel.blend_subpixel_rect(&mut dst, &lcd, 0x00FF_FFFF, shape);
        check(&dst, blend_subpixel_pixel(base, 0x00FF_FFFF, 0x0020_80C0));
        let mut dst = vec![base; 60];
        kernel.blend_color_rect(&mut dst, &src, shape);
        check(&dst, blend_color_pixel(base, 0xC080_4020));
    }
}

#[test]
fn kernels_stop_at_the_shorter_row() {
    for kernel in Kernel::available() {
        let mut dst = vec![0; 9];
        kernel.blend_mask(&mut dst, &[255; 20], 0x00FF_FFFF);
        assert_eq!(dst, [0x00FF_FFFF; 9]);
        let mut dst = vec![0; 20];
        kernel.blend_color(&mut dst, &[0xFF00_00FF; 9]);
        assert_eq!(dst[..9], [0xFF; 9]);
        assert_eq!(dst[9..], [0; 11]);
    }
}

#[test]
fn written_pixels_have_a_zero_top_byte() {
    for kernel in Kernel::available() {
        let mut dst = vec![0xFF00_0000; 17];
        kernel.blend_mask(&mut dst, &[128; 17], 0xFFFF_FFFF);
        assert!(dst.iter().all(|pixel| pixel >> 24 == 0), "{kernel:?}");
        let mut dst = vec![0; 17];
        kernel.blend_color(&mut dst, &[0x8080_8080; 17]);
        assert!(dst.iter().all(|pixel| pixel >> 24 == 0), "{kernel:?}");
    }
}
