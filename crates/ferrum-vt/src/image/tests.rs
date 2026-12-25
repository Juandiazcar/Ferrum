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

fn sixel(bytes: &str) -> Result<Picture, ImageError> {
    let shape = SixelShape::from_macro(9);
    decode(ImageSource::Sixel { shape, bytes: held(bytes.as_bytes()) })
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

#[test]
fn sixel_draws_bands_in_the_selected_color() {
    // The manual's example, "HI" in one color and a second band.
    let picture = sixel("#1;2;100;0;0#1~!2?~$#2;2;0;100;0?@-#1@").unwrap();
    assert_eq!((picture.width, picture.height, picture.end_y), (4, 7, 6));
    assert_eq!(pixel(&picture, 0, 0), [255, 0, 0, 255]);
    assert_eq!(pixel(&picture, 1, 0), [0, 255, 0, 255], "drawn over from the start of the band");
    assert_eq!(pixel(&picture, 1, 1), [0; 4], "nothing painted: transparent");
    assert_eq!(pixel(&picture, 3, 5), [255, 0, 0, 255]);
    assert_eq!(pixel(&picture, 0, 6), [255, 0, 0, 255]);
}

#[test]
fn sixel_colors_start_as_the_vt340s_and_hue_0_is_blue() {
    let color = |bytes: &str| pixel(&sixel(bytes).unwrap(), 0, 0);
    assert_eq!(color("#1~"), [51, 51, 204, 255]);
    assert_eq!(color("#9;1;0;50;100~"), [0, 0, 255, 255]);
    assert_eq!(color("#9;1;120;50;100~"), [255, 0, 0, 255]);
    assert_eq!(color("#9;1;240;50;100~"), [0, 255, 0, 255]);
    assert_eq!(color("#9;2;0;0;0#265;2;100;100;100~"), [255; 4], "registers wrap around");
}

#[test]
fn sixel_raster_attributes_give_the_shape_and_the_least_size() {
    let picture = sixel("\"2;1;5;8#1@").unwrap();
    assert_eq!((picture.original, picture.shown), ((5, 8), (5, 16)));
    let shown = |parameter| {
        let shape = SixelShape::from_macro(parameter);
        decode(ImageSource::Sixel { shape, bytes: held(b"~") }).unwrap().shown
    };
    assert_eq!(
        [0, 1, 2, 3, 4, 5, 6, 7, 8, 9].map(|p| shown(p).1),
        [12, 12, 30, 18, 18, 12, 12, 6, 6, 6]
    );
}
