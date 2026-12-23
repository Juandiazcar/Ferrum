//! What a program asks for with a few bytes about images costs the parser a bounded amount of work:
//! past it the step ends, so that other sessions get their turn (FR-SESS-009, NFR-PERF-04). These
//! tests count work, not time; the last two compare the time of much with that of little.

#![allow(clippy::unwrap_used, reason = "test code: a failed expectation is a failed test")]

use std::time::{Duration, Instant};

use ferrum_scrollback::{Scrollback, ScrollbackConfig};
use ferrum_vt::{
    DEFAULT_IMAGE_BYTES, ImageBytes, ImageJob, ImageRoom, ImageSource, MAX_IMAGE_WORK, MAX_IMAGES,
    MAX_PLACEMENTS, NullSink, Packing, Pause, RawFormat, Size, Terminal,
};

const ROWS: u16 = 24;
/// One pixel, kept as image 1.
const PIXEL: &str = "\x1b_Ga=t,i=1,q=2,s=1,v=1;AAAA/w==\x1b\\";
/// One read of a session's output.
const READ: usize = 64 * 1_024;

fn terminal() -> Terminal<NullSink> {
    let scrollback = Scrollback::new(ScrollbackConfig::new(5_000, 1_024).unwrap());
    let mut term = Terminal::new(Size::new(80, ROWS), scrollback, NullSink);
    term.set_image_room(&ImageRoom::new(DEFAULT_IMAGE_BYTES));
    term.parse(PIXEL.as_bytes());
    term
}

/// `count` placements of image 1 on the first row, under the text.
fn placements(count: usize) -> String {
    format!("\x1b[H{}", "\x1b_Ga=p,i=1,q=2,C=1,z=-1\x1b\\".repeat(count))
}

fn read_of(sequence: &str) -> Vec<u8> {
    sequence.repeat(READ / sequence.len()).into_bytes()
}

/// Lines that went to the history in each step of the parser, which must end for the work alone.
fn lines_by_step(term: &mut Terminal<NullSink>, mut bytes: &[u8]) -> Vec<u64> {
    let mut lines = Vec::new();
    while !bytes.is_empty() {
        let before = term.scrollback().pushed_lines();
        let (used, pause) = term.parse_step(bytes);
        bytes = bytes.get(used..).unwrap();
        assert!(pause == Some(Pause::Work) || bytes.is_empty(), "{pause:?}");
        lines.push(term.scrollback().pushed_lines() - before);
    }
    lines
}

#[test]
fn a_placement_of_many_rows_scrolls_a_bounded_number_of_lines_in_a_step() {
    let mut term = terminal();
    // A sixth of a kilobyte of these would be 60 000 line feeds.
    let lines = lines_by_step(&mut term, &read_of("\x1b_Ga=p,i=1,q=2,r=9999\x1b\\"));
    // The last command of a step may go over: by the rows of the largest image.
    let most = MAX_IMAGE_WORK as u64 + 10_000 / 20;
    assert!(lines.iter().all(|&lines| lines <= most), "{lines:?}");
    assert!(lines.len() > 50, "the work took {} steps", lines.len());
    assert_eq!(term.cursor().y, usize::from(ROWS) - 1);
}

#[test]
fn a_placement_covers_no_more_than_the_largest_image() {
    let mut term = terminal();
    term.parse(b"\x1b_Ga=p,i=1,q=2,c=65535,r=65535\x1b\\");
    let placed = &term.image_placements()[0];
    assert_eq!((placed.cols, placed.rows), (1_000, 500), "10 000 pixels a side, cells of 10 x 20");
}

#[test]
fn commands_that_go_through_every_placement_are_counted_as_work() {
    let mut term = terminal();
    let sixel = |n| format!("\x1b[2;{}H\x1bPq~\x1b\\", 1 + n % 80);
    let sixels = (0..250).map(sixel).collect::<Vec<_>>().concat();
    term.parse(placements(MAX_PLACEMENTS).as_bytes());
    term.parse(sixels.as_bytes());
    assert_eq!(term.image_placements().len(), MAX_PLACEMENTS);
    let steps = lines_by_step(&mut term, &read_of("\x1b_Ga=d,d=c\x1b\\")).len();
    assert!(steps > 20, "{steps} steps");
}

#[test]
fn rows_that_scroll_one_by_one_move_the_images_once() {
    let mut term = terminal();
    term.parse(placements(MAX_PLACEMENTS).as_bytes());
    term.parse(b"\x1b[5;5H\x1bPq~\x1b\\\x1b[3;20r\x1b[20;1H");
    let version = term.image_version();
    assert_eq!(term.parse_step(b"\n\n"), (2, None));
    assert_eq!(term.image_version(), version + 1, "two line feeds moved an image");
    assert_eq!(term.image_placements().last().unwrap().line, 2);
    // Its rows leave the region, and then nothing moves any more.
    assert_eq!(lines_by_step(&mut term, &read_of("\n")).len(), 1);
    assert_eq!(term.image_placements().len(), MAX_PLACEMENTS - 1);
    let version = term.image_version();
    assert_eq!(lines_by_step(&mut term, &read_of("\n")).len(), 1);
    assert_eq!(term.image_version(), version, "nothing to send again");
}

#[test]
fn rows_that_scroll_up_and_down_are_counted_as_work() {
    let mut term = terminal();
    term.parse(format!("{}\x1b[3;20r", placements(MAX_PLACEMENTS)).as_bytes());
    let steps = lines_by_step(&mut term, &read_of("\x1b[S\x1b[T")).len();
    assert!(steps > 20, "{steps} steps");
}

/// Shows a transparent image of a pixel a cell over the whole of a large screen, with `older` of
/// them on it: the best time of several.
fn time_over(older: usize) -> Duration {
    let scrollback = Scrollback::new(ScrollbackConfig::new(0, 1_024).unwrap());
    let mut term = Terminal::new(Size::new(400, 120), scrollback, NullSink);
    term.set_image_room(&ImageRoom::new(DEFAULT_IMAGE_BYTES));
    term.set_cell_size((1, 1));
    let image = b"\x1b[?80h\x1bP7;1q\"1;1;400;120~\x1b\\";
    term.parse(&image.repeat(older));
    let mut once = |_| {
        assert_eq!(term.parse_step(image).1, Some(Pause::Image));
        let result = term.take_image_job().unwrap().run();
        let start = Instant::now();
        let _picture = term.image_decoded(result).unwrap();
        start.elapsed()
    };
    let best = (0..5).map(&mut once).min().unwrap();
    assert_eq!(term.image_placements().len(), older + 5);
    best
}

/// Each cell is read once, whatever is below it.
#[test]
fn a_transparent_image_over_many_costs_little_more_than_over_none() {
    let (none, many) = (time_over(0), time_over(MAX_IMAGES - 10));
    assert!(many < 10 * none, "{many:?} over many, {none:?} over none");
}

/// A picture to make room for goes without a look at the others.
#[test]
fn making_room_among_many_pictures_costs_little_more_than_among_few() {
    let time = |count: u32| {
        let room = ImageRoom::new(256 << 20);
        let album = room.album();
        for key in 0..count {
            let bytes = ImageBytes::copy(&[7; 4], &room).unwrap();
            let (format, packing) = (RawFormat::Rgba, Packing::Plain);
            let source = ImageSource::Raw { format, size: (1, 1), packing, bytes };
            album.keep(key, ImageJob::new(source, &room).run().unwrap());
        }
        let start = Instant::now();
        room.set_limit(0);
        assert!(!album.has(count - 1) && room.used() == 0);
        start.elapsed()
    };
    let few = (0..5).map(|_| time(1_000)).min().unwrap();
    let many = (0..3).map(|_| time(30_000)).min().unwrap();
    assert!(many < 300 * few, "{many:?} for 30 times as many as {few:?}");
}
