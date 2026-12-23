//! Everything an image allocates, from the first byte of it to its last pixel, is inside the room
//! of the images (`docs/03` §2: a hard cap), and counted there before it is allocated. `dhat`
//! counts what the terminal, the decoders and the PNG and zlib libraries really take. One test per
//! binary: it profiles the whole process.

#![allow(
    clippy::expect_used,
    clippy::unwrap_used,
    reason = "test code: a failed expectation is a failed test"
)]

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use ferrum_scrollback::{Scrollback, ScrollbackConfig};
use ferrum_vt::{
    Album, DEFAULT_IMAGE_BYTES, ImageRoom, MAX_PLACEMENTS, NullSink, Pause, Size, Terminal,
};

#[path = "support/png_file.rs"]
mod png_file;

use png_file::{Order, black, zlib};

#[cfg(not(miri))] // dhat is not supported under Miri
#[global_allocator]
static ALLOC: dhat::Alloc = dhat::Alloc;

/// What is not of an image: the text of a string cut by the end of a read, the lines of the screen
/// that scroll.
const OTHERS: usize = 4 * 1_024;

/// Bytes no compressor makes smaller.
fn noise(count: usize) -> Vec<u8> {
    let mut state = 1_u32;
    let next = || {
        state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        state.to_be_bytes()[0]
    };
    std::iter::repeat_with(next).take(count).collect()
}

/// The pixels of a file: whether they get smaller in it.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Fill {
    Noise,
    Flat,
}

fn png(size: (u32, u32), color: png::ColorType, depth: png::BitDepth, look: Fill) -> Vec<u8> {
    let mut file = Vec::new();
    let mut encoder = png::Encoder::new(&mut file, size.0, size.1);
    encoder.set_color(color);
    encoder.set_depth(depth);
    if color == png::ColorType::Indexed {
        encoder.set_palette(vec![7; 768]);
        encoder.set_trns(vec![100; 256]);
    }
    let row = color.samples() * size.0 as usize * depth as usize / 8;
    let bytes = row * size.1 as usize;
    let pixels = if look == Fill::Noise { noise(bytes) } else { vec![3; bytes] };
    let mut writer = encoder.write_header().expect("header");
    writer.write_image_data(&pixels).expect("pixels");
    writer.finish().expect("end");
    file
}

/// An image in chunks of 4 096 characters, as the protocol asks for.
fn kitty(keys: &str, content: &[u8]) -> Vec<u8> {
    let text = STANDARD.encode(content);
    let mut out = format!("\x1b_Ga=T,C=1,{keys},m=1;\x1b\\").into_bytes();
    for part in text.as_bytes().chunks(4_096) {
        out.extend([b"\x1b_Gm=1;", part, b"\x1b\\"].concat());
    }
    out.extend(b"\x1b_Gm=0;\x1b\\");
    out
}

fn sixel(bands: &str) -> Vec<u8> {
    format!("\x1b[H\x1bP9;1q{bands}\x1b\\").into_bytes()
}

/// Every kind of image, and what it does to the memory.
fn cases() -> Vec<(&'static str, Vec<u8>)> {
    use png::BitDepth::{Eight, One, Sixteen};
    use png::ColorType::{Grayscale, Indexed, Rgb, Rgba};
    let picture = png((600, 400), Rgb, Eight, Fill::Noise);
    let inline = format!("\x1b[H\x1b]1337;File=inline=1:{}\x07", STANDARD.encode(&picture));
    let mut unfinished = kitty("f=100", &noise(5 << 20));
    unfinished.truncate(unfinished.len() - 20);
    vec![
        ("raw", kitty("s=500,v=500", &noise(1_000_000))),
        ("raw, too much", kitty("s=800,v=600", &noise(1_920_000))),
        ("raw, zlib", kitty("s=9000,v=5000,o=z", &zlib(&vec![9; 180_000_000]))),
        ("png", kitty("f=100", &picture)),
        ("png, wide", kitty("f=100", &png((10_000, 600), Rgba, Sixteen, Fill::Flat))),
        ("png, tall", kitty("f=100", &png((90, 9_000), Rgba, Eight, Fill::Flat))),
        ("png, tiny", kitty("f=100", &png((3, 3), Rgba, Eight, Fill::Noise))),
        ("png, black and white", kitty("f=100", &png((9_000, 7_000), Grayscale, One, Fill::Flat))),
        ("png, palette", kitty("f=100", &png((3_000, 2_000), Indexed, Eight, Fill::Flat))),
        ("png, zlib", kitty("f=100,o=z", &zlib(&png((2_000, 2_000), Rgba, Eight, Fill::Flat)))),
        ("png, gray", kitty("f=100", &black(900, Order::TopDown, b""))),
        ("interlaced", kitty("f=100", &black(900, Order::Interlaced, b""))),
        ("interlaced, too large", kitty("f=100", &black(1_300, Order::Interlaced, b""))),
        ("sixel", sixel(&"#1!600~$#2!300~-".repeat(150))),
        ("sixel, wide", sixel(&"!10000~-".repeat(300))),
        ("sixel, much data", sixel(&format!("{}-", "#3~#4@".repeat(250)).repeat(600))),
        ("sixel, too much data", sixel(&format!("{}-", "#3~#4@".repeat(250)).repeat(1_400))),
        ("iTerm2", inline.into_bytes()),
        ("unfinished", unfinished),
    ]
}

struct Owner {
    term: Terminal<NullSink>,
    room: ImageRoom,
    album: Album,
    shown: usize,
}

impl Owner {
    fn new(room: &ImageRoom) -> Self {
        let config = ScrollbackConfig::new(0, 1_024).expect("config");
        let mut term = Terminal::new(Size::new(80, 24), Scrollback::new(config), NullSink);
        term.set_image_room(room);
        Self { term, room: room.clone(), album: room.album(), shown: 0 }
    }

    /// What is allocated has a part of the room.
    fn check(&self, name: &str) {
        let now = dhat::HeapStats::get().curr_bytes;
        let used = self.room.used();
        assert!(now <= used + OTHERS, "{name}: {now} bytes, {used} of them counted");
    }

    fn feed(&mut self, name: &str, bytes: &[u8]) {
        for read in bytes.chunks(64 * 1_024) {
            let mut rest = read;
            while !rest.is_empty() {
                let (used, pause) = self.term.parse_step(rest);
                rest = rest.get(used..).unwrap();
                self.check(name);
                if pause == Some(Pause::Image) {
                    self.decode(name);
                }
            }
        }
    }

    fn decode(&mut self, name: &str) {
        let mut job = self.term.take_image_job().expect("an image");
        let result = loop {
            let result = job.step();
            self.check(name);
            if let Some(result) = result {
                break result;
            }
        };
        drop(job);
        if let Some((key, picture)) = self.term.image_decoded(result) {
            self.album.keep(key, picture);
            self.shown += 1;
        }
        let album = &self.album;
        self.term.retain_images(|key| album.has(key));
    }
}

/// Every place an image can have, on both screens of eleven sessions: they would take more than the
/// room, so the last session does not get all of them.
fn places_take_no_more_than_the_room(owners: &mut [Owner]) {
    let mut grids = 0;
    for image in [1, 2] {
        for owner in owners.iter_mut() {
            if image == 2 {
                let before = dhat::HeapStats::get().curr_bytes;
                owner.term.parse(b"\x1b[?1049h");
                grids += dhat::HeapStats::get().curr_bytes - before;
            }
            let pixel = format!("\x1b_Ga=t,i={image},q=2,s=1,v=1;AAAA/w==\x1b\\");
            owner.term.parse(pixel.as_bytes());
            let place = format!("\x1b_Ga=p,i={image},q=2,C=1\x1b\\");
            for _ in 0..MAX_PLACEMENTS + 10 {
                owner.term.parse(place.as_bytes());
                let now = dhat::HeapStats::get().curr_bytes;
                let used = owner.room.used();
                assert!(used <= DEFAULT_IMAGE_BYTES);
                assert!(now <= used + grids + OTHERS, "{now} bytes, {used} of them counted");
            }
        }
        let first = owners.first().expect("one").term.image_placements().len();
        assert_eq!(first, MAX_PLACEMENTS, "image {image}");
    }
    let last = owners.last().expect("one").term.image_placements().len();
    assert!(last < MAX_PLACEMENTS, "{last}: there was no room for all");
}

fn images_take_no_more_than_their_room() {
    let cases = cases();
    let rooms = [(); 2].map(|()| ImageRoom::new(DEFAULT_IMAGE_BYTES));
    let mut owner = Owner::new(&rooms[0]);
    let mut owners: Vec<_> = (0..11).map(|_| Owner::new(&rooms[1])).collect();
    let _profiler = dhat::Profiler::builder().testing().build();
    // One after the other in the same room: the pictures shown before make place for the next.
    for (name, bytes) in cases {
        let shown = owner.shown;
        owner.feed(name, &bytes);
        let peak = dhat::HeapStats::get().max_bytes;
        assert!(peak <= DEFAULT_IMAGE_BYTES + OTHERS, "{name}: {peak} bytes at once");
        let is_refused = name.contains("too") || name == "unfinished";
        assert_eq!(owner.shown > shown, !is_refused, "{name}");
    }
    drop((owner, rooms));
    places_take_no_more_than_the_room(&mut owners);
}

fn main() {
    ferrum_testkit::single_test::single_test(
        "images_take_no_more_than_their_room",
        images_take_no_more_than_their_room,
    );
}
