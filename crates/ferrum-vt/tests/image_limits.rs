//! Large and hostile images against the caps of the decoders (`docs/10` §3 item 8). Not among the
//! unit tests of `src/image/`, because those run under Miri every night and these decode megabytes.

#![allow(clippy::unwrap_used, reason = "test code: a failed expectation is a failed test")]

use std::io::Write;

use ferrum_vt::{
    ImageError, ImageJob, ImageSource, MAX_IMAGE_BYTES, PIXEL_BYTES, Packing, Picture, RawFormat,
    SixelShape,
};
use flate2::Compression;
use flate2::write::ZlibEncoder;

const ROOM: usize = 1_024 * 1_024;

fn zlib(bytes: &[u8]) -> Vec<u8> {
    let mut out = ZlibEncoder::new(Vec::new(), Compression::best());
    out.write_all(bytes).unwrap();
    out.finish().unwrap()
}

fn raw(format: RawFormat, size: (u32, u32), packing: Packing, bytes: Vec<u8>) -> ImageSource {
    ImageSource::Raw { format, size, packing, bytes }
}

fn decode(source: ImageSource) -> Result<Picture, ImageError> {
    ImageJob::new(source, ROOM).run()
}

fn sixel(bytes: &str) -> Result<Picture, ImageError> {
    let shape = SixelShape::from_macro(9);
    decode(ImageSource::Sixel { shape, bytes: bytes.as_bytes().to_vec() })
}

#[test]
fn a_scaled_image_never_exceeds_its_room_whatever_its_shape() {
    for size in [(10_000, 1), (1, 10_000), (999, 997), (5_000, 3), (7, 7)] {
        for room in [PIXEL_BYTES, 100, 4_096] {
            let bytes = vec![9; size.0 as usize * size.1 as usize * 3];
            let source = raw(RawFormat::Rgb, size, Packing::Plain, bytes);
            let picture = ImageJob::new(source, room).run().unwrap();
            assert!(picture.pixels.len() <= room, "{size:?} in {room}: {picture:?}");
            let pixels = picture.width as usize * picture.height as usize;
            assert_eq!(picture.pixels.len(), pixels * PIXEL_BYTES);
            assert!(picture.pixels.chunks(4).all(|pixel| pixel == [9, 9, 9, 255]));
        }
    }
}

#[test]
fn a_decompression_bomb_is_stopped_at_the_cap() {
    let bomb = zlib(&vec![0; MAX_IMAGE_BYTES + 1]);
    assert!(bomb.len() < 64 * 1_024);
    let source = ImageSource::Png { packing: Packing::Zlib, bytes: bomb.clone() };
    assert_eq!(decode(source), Err(ImageError::TooLarge));
    // Raw pixels are inflated row by row up to the size declared, never whole.
    let picture = decode(raw(RawFormat::Rgb, (2, 2), Packing::Zlib, bomb)).unwrap();
    assert_eq!(picture.pixels.len(), 4 * PIXEL_BYTES);
}

#[test]
fn hostile_sixel_data_is_bounded() {
    assert_eq!(sixel("!4294967295~"), Err(ImageError::TooLarge));
    assert_eq!(sixel("!99999999999999999999~"), Err(ImageError::TooLarge));
    assert_eq!(sixel("\"1;1;4294967295;4294967295~"), Err(ImageError::TooLarge));
    assert_eq!(sixel(&"-".repeat(1_000_000)), Err(ImageError::Invalid), "nothing painted");
    assert_eq!(sixel(&format!("{}~", "-".repeat(1_000_000))), Err(ImageError::TooLarge));
    assert_eq!(sixel(&"!9999~$".repeat(140_000)), Err(ImageError::TooLarge), "too much work");
    assert_eq!(sixel(""), Err(ImageError::Invalid));
    assert!(sixel("!!!#;;;;;;;\"~").is_ok());
}

#[test]
fn a_step_is_short_whatever_the_data() {
    let cases = [
        ImageSource::Sixel { shape: SixelShape::from_macro(0), bytes: b"!9999~$".repeat(2_000) },
        raw(RawFormat::Rgba, (9_000, 7_000), Packing::Zlib, zlib(&vec![7; 4 * 9_000 * 700])),
    ];
    for source in cases {
        let mut job = ImageJob::new(source, ROOM);
        let mut steps = 0;
        while job.step().is_none() {
            steps += 1;
        }
        assert!(steps > 10, "the work is cut into steps");
        assert_eq!(job.step(), Some(Err(ImageError::Abandoned)), "a result is given once");
    }
}
