//! Large and hostile images against the caps of the decoders (`docs/10` §3 item 8). Not among the
//! unit tests of `src/image/`, because those run under Miri every night and these decode megabytes.

#![allow(clippy::unwrap_used, reason = "test code: a failed expectation is a failed test")]

use ferrum_vt::{
    ImageBytes, ImageError, ImageJob, ImageRoom, ImageSource, PIXEL_BYTES, Packing, Picture,
    RawFormat, SixelShape,
};

#[path = "support/png_file.rs"]
mod png_file;

use png_file::{Order, black, chunk, zlib};

const ROOM: usize = 1_024 * 1_024;
/// What a room keeps for itself, and at most for the record of a picture.
const OF_THE_ROOM: usize = 32 * 1_024;
const OF_A_PICTURE: usize = 512;

/// Data in a room of its own, larger than the default one.
fn held(bytes: &[u8]) -> ImageBytes {
    ImageBytes::copy(bytes, &ImageRoom::new(64 * ROOM)).unwrap()
}

fn raw(format: RawFormat, size: (u32, u32), packing: Packing, bytes: &[u8]) -> ImageSource {
    ImageSource::Raw { format, size, packing, bytes: held(bytes) }
}

fn decode(source: ImageSource) -> Result<Picture, ImageError> {
    ImageJob::new(source, &ImageRoom::new(ROOM)).run()
}

fn sixel(bytes: &str) -> Result<Picture, ImageError> {
    let shape = SixelShape::from_macro(9);
    decode(ImageSource::Sixel { shape, bytes: held(bytes.as_bytes()) })
}

#[test]
fn a_scaled_image_never_exceeds_its_room_whatever_its_shape() {
    for size in [(10_000, 1), (1, 10_000), (999, 997), (5_000, 3), (70, 70)] {
        for limit in [16 * 1_024, 64 * 1_024] {
            let bytes = vec![9; size.0 as usize * size.1 as usize * 3];
            let source = raw(RawFormat::Rgb, size, Packing::Plain, &bytes);
            let room = ImageRoom::new(OF_THE_ROOM + OF_A_PICTURE + limit);
            let Ok(picture) = ImageJob::new(source, &room).run() else {
                let row = size.0 as usize * 3;
                assert!(row > limit / 8 * 7, "{size:?} in {limit}: there was room");
                continue;
            };
            assert!(
                picture.pixels.len() <= limit + OF_A_PICTURE,
                "{size:?} in {limit}: {picture:?}"
            );
            let pixels = picture.width as usize * picture.height as usize;
            assert_eq!(picture.pixels.len(), pixels * PIXEL_BYTES);
            let others = room.used() - picture.pixels.capacity();
            assert!((1..=OF_A_PICTURE).contains(&others), "{others} besides the pixels");
            assert!(picture.pixels.chunks(4).all(|pixel| pixel == [9, 9, 9, 255]));
        }
    }
}

#[test]
fn a_decompression_bomb_is_inflated_only_as_far_as_the_image_goes() {
    let bomb = zlib(&vec![0; 32 * ROOM]);
    assert!(bomb.len() < 64 * 1_024);
    let source = ImageSource::Png { packing: Packing::Zlib, bytes: held(&bomb) };
    assert_eq!(decode(source).err(), Some(ImageError::Invalid));
    let picture = decode(raw(RawFormat::Rgb, (2, 2), Packing::Zlib, &bomb)).unwrap();
    assert_eq!(picture.pixels.len(), 4 * PIXEL_BYTES);
}

#[test]
fn hostile_sixel_data_is_bounded() {
    assert_eq!(sixel("!4294967295~").err(), Some(ImageError::TooLarge));
    assert_eq!(sixel("!99999999999999999999~").err(), Some(ImageError::TooLarge));
    assert_eq!(sixel("\"1;1;4294967295;4294967295~").err(), Some(ImageError::TooLarge));
    assert_eq!(sixel(&"-".repeat(1_000_000)).err(), Some(ImageError::Invalid), "nothing painted");
    assert_eq!(sixel(&format!("{}~", "-".repeat(1_000_000))).err(), Some(ImageError::TooLarge));
    assert_eq!(
        sixel(&"!9999~$".repeat(140_000)).err(),
        Some(ImageError::TooLarge),
        "too much work"
    );
    assert_eq!(sixel("").err(), Some(ImageError::Invalid));
    assert!(sixel("!!!#;;;;;;;\"~").is_ok());
}

/// Steps until the result, and the result.
fn steps(source: ImageSource) -> (usize, Result<Picture, ImageError>) {
    let mut job = ImageJob::new(source, &ImageRoom::new(ROOM));
    let mut steps = 1;
    loop {
        if let Some(result) = job.step() {
            assert_eq!(job.step().unwrap().err(), Some(ImageError::Abandoned), "given once");
            return (steps, result);
        }
        steps += 1;
    }
}

/// Bytes a decoder reads in one step.
const STEP: usize = 64 * 1_024;

#[test]
fn a_step_reads_a_little_of_the_data_whatever_it_says() {
    let plain = |bytes: &[u8]| ImageSource::Png { packing: Packing::Plain, bytes: held(bytes) };
    let zlibbed = |bytes: &[u8]| ImageSource::Png { packing: Packing::Zlib, bytes: held(bytes) };
    // Chunks and blocks without data: nothing comes of them however much is read.
    for (name, empty) in [("IDAT", chunk(*b"IDAT", b"")), ("other", chunk(*b"teSt", b""))] {
        let file = black(8, Order::TopDown, &empty.repeat(40_000));
        for source in [plain(&file), zlibbed(&zlib(&file))] {
            let (steps, result) = steps(source);
            assert_eq!(result.unwrap().original, (8, 8), "{name}");
            assert!(steps > file.len() / STEP, "{name}: {steps} steps for {}", file.len());
        }
    }
    let blocks = [&[0x78, 0x01][..], &[0, 0, 0, 0xFF, 0xFF].repeat(200_000)].concat();
    let (count, result) = steps(raw(RawFormat::Rgb, (1, 1), Packing::Zlib, &blocks));
    assert_eq!(result.err(), Some(ImageError::Truncated));
    assert!(count > blocks.len() / STEP, "{count} steps");
}

#[test]
fn a_step_makes_a_little_of_the_picture_whatever_the_format() {
    // A row a step; an interlaced image has more of them, and then those of its frame.
    let interlaced = ImageSource::Png {
        packing: Packing::Plain,
        bytes: held(&black(700, Order::Interlaced, b"")),
    };
    let rows = raw(RawFormat::Rgba, (900, 700), Packing::Zlib, &zlib(&vec![7; 4 * 900 * 700]));
    let painted = ImageSource::Sixel {
        shape: SixelShape::from_macro(0),
        bytes: held(&b"!9999~$".repeat(2_000)),
    };
    for (source, least) in [(interlaced, 2 * 700), (rows, 700), (painted, 2_000 / 110)] {
        let (count, result) = steps(source);
        assert!(result.is_ok() && count >= least, "{count} steps, {least} expected: {result:?}");
    }
    // The longest sixel token there is, and one character after the other that says nothing.
    for data in [format!("!{}~", "0".repeat(900_000)), "\n".repeat(900_000)] {
        let shape = SixelShape::from_macro(0);
        let (count, _) = steps(ImageSource::Sixel { shape, bytes: held(data.as_bytes()) });
        assert!(count > 100, "{count} steps");
    }
}

#[test]
fn an_interlaced_image_is_put_together_from_its_passes() {
    let mut file = black(9, Order::Interlaced, b"");
    let picture = decode(ImageSource::Png { packing: Packing::Plain, bytes: held(&file) }).unwrap();
    assert_eq!((picture.width, picture.height), (9, 9));
    assert!(picture.pixels.chunks(4).all(|pixel| pixel == [0, 0, 0, 255]));
    file.truncate(file.len() - 20);
    assert!(decode(ImageSource::Png { packing: Packing::Plain, bytes: held(&file) }).is_err());
}
