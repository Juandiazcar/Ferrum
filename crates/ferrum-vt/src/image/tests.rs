//! Decoding: the pixels of each format, the scaling, and bad data. The caps are
//! in `tests/image_limits.rs`.

use std::io::Write;

use flate2::Compression;
use flate2::write::ZlibEncoder;

use super::room::{PICTURE_RECORD, ROOM_RECORD};
use super::*;
use crate::limits::MAX_IMAGE_SIDE;

const ROOM: usize = 1_024 * 1_024;

fn zlib(bytes: &[u8]) -> Vec<u8> {
    let mut out = ZlibEncoder::new(Vec::new(), Compression::best());
    out.write_all(bytes).unwrap();
    out.finish().unwrap()
}

fn held(bytes: &[u8]) -> ImageBytes {
    ImageBytes::copy(bytes, &ImageRoom::new(ROOM)).unwrap()
}

fn raw(format: RawFormat, size: (u32, u32), packing: Packing, bytes: &[u8]) -> ImageSource {
    ImageSource::Raw { format, size, packing, bytes: held(bytes) }
}

fn png(size: (u32, u32), color: ::png::ColorType, bytes: &[u8]) -> Vec<u8> {
    let mut file = Vec::new();
    let mut encoder = ::png::Encoder::new(&mut file, size.0, size.1);
    encoder.set_color(color);
    encoder.write_header().unwrap().write_image_data(bytes).unwrap();
    file
}

fn decode(source: ImageSource) -> Result<Picture, ImageError> {
    ImageJob::new(source, &ImageRoom::new(ROOM)).run()
}

fn pixel(picture: &Picture, x: usize, y: usize) -> [u8; 4] {
    let from = (y * picture.width as usize + x) * PIXEL_BYTES;
    picture.pixels[from..from + PIXEL_BYTES].try_into().unwrap()
}

#[test]
fn raw_pixels_are_read_with_and_without_alpha_and_compression() {
    let rgb = vec![255, 0, 0, 0, 0, 255];
    for (packing, bytes) in [(Packing::Plain, rgb.clone()), (Packing::Zlib, zlib(&rgb))] {
        let picture = decode(raw(RawFormat::Rgb, (2, 1), packing, &bytes)).unwrap();
        assert_eq!(picture.pixels, [255, 0, 0, 255, 0, 0, 255, 255]);
        assert!(picture.is_opaque);
    }
    let half = decode(raw(RawFormat::Rgba, (1, 1), Packing::Plain, &[200, 100, 0, 128]));
    let half = half.unwrap();
    assert_eq!(half.pixels, [100, 50, 0, 128], "the colors are multiplied by the alpha");
    assert!(!half.is_opaque);
}

#[test]
fn png_files_of_every_color_type_are_read() {
    let gray = png((2, 1), ::png::ColorType::Grayscale, &[0, 255]);
    let picture = decode(ImageSource::Png { packing: Packing::Plain, bytes: held(&gray) }).unwrap();
    assert_eq!(picture.pixels, [0, 0, 0, 255, 255, 255, 255, 255]);
    let rgba = png((1, 1), ::png::ColorType::Rgba, &[10, 20, 30, 0]);
    let picture =
        decode(ImageSource::Png { packing: Packing::Zlib, bytes: held(&zlib(&rgba)) }).unwrap();
    assert_eq!(picture.pixels, [0, 0, 0, 0]);
}

#[test]
fn a_large_image_is_averaged_down_to_the_room_it_has() {
    // 80 x 40, left half white and right half black, where 4 KiB are left.
    let row = [[255; 120], [0; 120]].concat();
    let source = raw(RawFormat::Rgb, (80, 40), Packing::Plain, &row.repeat(40));
    let room = ImageRoom::new(ROOM_RECORD + PICTURE_RECORD + 4_096);
    let picture = ImageJob::new(source, &room).run().unwrap();
    assert_eq!((picture.width, picture.height, picture.original), (39, 19, (80, 40)));
    assert_eq!(pixel(&picture, 18, 1), [255; 4]);
    assert_eq!(pixel(&picture, 20, 0), [0, 0, 0, 255]);
}

#[test]
fn sizes_and_data_that_do_not_match_are_refused() {
    let declared = |size, bytes: &[u8]| decode(raw(RawFormat::Rgba, size, Packing::Plain, bytes));
    assert_eq!(declared((0, 1), &[]).err(), Some(ImageError::Invalid));
    assert_eq!(declared((2, 2), &[0; 15]).err(), Some(ImageError::Truncated));
    assert_eq!(declared((MAX_IMAGE_SIDE + 1, 1), &[]).err(), Some(ImageError::TooLarge));
    assert_eq!(
        declared((9_000, 9_000), &[]).err(),
        Some(ImageError::TooLarge),
        "over 64 megapixels"
    );
    assert_eq!(declared((u32::MAX, u32::MAX), &[]).err(), Some(ImageError::TooLarge));
    let garbage = ImageSource::Png { packing: Packing::Plain, bytes: held(b"not a png") };
    assert!(decode(garbage).is_err());
    let garbage = raw(RawFormat::Rgb, (1, 1), Packing::Zlib, b"not zlib");
    assert_eq!(decode(garbage).err(), Some(ImageError::Invalid));
}

#[test]
fn a_png_file_that_declares_more_than_it_has_costs_nothing() {
    let mut file = png((1, 1), ::png::ColorType::Rgb, &[1, 2, 3]);
    // The header declares 8 000 x 8 000 pixels: its checksum is wrong then, or its data short.
    file[16..24].copy_from_slice(&[0, 0, 0x1F, 0x40, 0, 0, 0x1F, 0x40]);
    assert!(decode(ImageSource::Png { packing: Packing::Plain, bytes: held(&file) }).is_err());
}
