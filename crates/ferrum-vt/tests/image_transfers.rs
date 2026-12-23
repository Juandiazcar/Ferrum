//! Images on their way in: what they take from the room of the images, what ends them, and the
//! images of iTerm2 in parts (FR-TERM-009, FR-TERM-012, FR-TERM-013).

#![allow(clippy::unwrap_used, reason = "test code: a failed expectation is a failed test")]

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use ferrum_scrollback::{Scrollback, ScrollbackConfig};
use ferrum_vt::{
    DEFAULT_IMAGE_BYTES, Event, EventSink, ImageRoom, MAX_OSC_BYTES, Pause, Size, Terminal,
};

#[derive(Default)]
struct Replies(String);

impl EventSink for Replies {
    fn event(&mut self, event: Event<'_>) {
        if let Event::Reply(bytes) = event {
            self.0.push_str(&String::from_utf8_lossy(bytes));
        }
    }
}

fn terminal(room: &ImageRoom) -> Terminal<Replies> {
    let scrollback = Scrollback::new(ScrollbackConfig::new(100, 1_024).unwrap());
    let mut term = Terminal::new(Size::new(80, 24), scrollback, Replies::default());
    term.set_image_room(room);
    term
}

fn room() -> ImageRoom {
    ImageRoom::new(DEFAULT_IMAGE_BYTES)
}

fn answers(term: &mut Terminal<Replies>, bytes: &[u8]) -> String {
    term.sink_mut().0.clear();
    term.parse(bytes);
    std::mem::take(&mut term.sink_mut().0)
}

/// Sends `bytes` of data for image 1, not its last chunk.
fn chunk(bytes: usize) -> Vec<u8> {
    format!("\x1b_Gm=1;{}\x1b\\", STANDARD.encode(vec![7; bytes])).into_bytes()
}

const BEGIN: &[u8] = b"\x1b_Ga=T,i=1,s=9,v=9,m=1;\x1b\\";

/// A PNG file of `side` by `side` gray pixels that does not compress.
fn png(side: u32) -> Vec<u8> {
    let mut file = Vec::new();
    let mut encoder = png::Encoder::new(&mut file, side, side);
    encoder.set_color(png::ColorType::Grayscale);
    let mut state = 1_u32;
    let next = || {
        state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        state.to_be_bytes()[0]
    };
    let pixels: Vec<u8> = std::iter::repeat_with(next).take((side * side) as usize).collect();
    encoder.write_header().unwrap().write_image_data(&pixels).unwrap();
    file
}

/// An image as today's `imgcat` sends it.
fn in_parts(args: &str, file: &[u8]) -> String {
    let text = STANDARD.encode(file);
    let part = |part| format!("\x1b]1337;FilePart={}\x07", String::from_utf8_lossy(part));
    let parts = text.as_bytes().chunks(200).map(part).collect::<Vec<_>>().concat();
    format!("\x1b]1337;MultipartFile={args}\x07{parts}\x1b]1337;FileEnd\x07")
}

#[test]
fn an_image_being_sent_takes_from_the_room_and_gives_it_back() {
    let room = room();
    let mut term = terminal(&room);
    term.parse(BEGIN);
    term.parse(&chunk(300_000));
    assert!(room.used() >= 300_000, "{}", room.used());
    let progress = term.image_progress().unwrap();
    term.parse(b"text, which is no chunk");
    assert_eq!(term.image_progress(), Some(progress));
    term.parse(&chunk(3));
    assert_ne!(term.image_progress(), Some(progress), "another one came");
    term.abandon_image();
    assert_eq!(term.image_progress(), None);
    assert!(room.used() < 4_096, "what the program is told about: {}", room.used());
    assert_eq!(
        answers(&mut term, &chunk(3)),
        "\x1b_Gi=1;ETIMEDOUT:The image was not sent to its end\x1b\\"
    );
    assert_eq!(answers(&mut term, b"\x1b_Gm=0;AAAA\x1b\\"), "", "told once");
    assert_eq!(answers(&mut term, b"\x1b_Ga=T,i=2,s=1,v=1;AAAAAA==\x1b\\"), "\x1b_Gi=2;OK\x1b\\");
}

#[test]
fn an_unfinished_sixel_takes_from_the_room_until_it_is_given_up() {
    let room = room();
    let mut term = terminal(&room);
    term.parse(b"\x1bPq");
    term.parse(&b"~".repeat(300_000));
    assert!(room.used() >= 300_000 && term.image_progress().is_some());
    term.abandon_image();
    assert_eq!((room.used(), term.image_progress()), (0, None));
    term.parse(b"~~~\x1b\\shown");
    assert_eq!(term.image_placements(), []);
    assert!(term.dump().contains("|shown"), "the rest of the string is dropped");
}

/// What one session has on its way never takes more than one image may.
#[test]
fn a_session_sends_one_image_at_a_time() {
    let room = room();
    let mut term = terminal(&room);
    term.parse(BEGIN);
    let first = term.image_progress().unwrap();
    (0..12).for_each(|_| term.parse(&chunk(80_000)));
    let next = term.image_progress().unwrap();
    assert_eq!(first.0, next.0, "the same image");
    assert!(room.used() >= 960_000);
    // Sixel data begins, with the other image open: that one is given up.
    term.parse(b"\x1bPq");
    term.parse(&b"~".repeat(500_000));
    assert!((500_000..530_000).contains(&room.used()), "{}", room.used());
    assert_ne!(term.image_progress().unwrap().0, first.0, "another image");
    term.parse(b"\x1b\\");
    assert_eq!(
        answers(&mut term, &chunk(3)),
        "\x1b_Gi=1;ETIMEDOUT:The image was not sent to its end\x1b\\"
    );
    // And so do the others for each other.
    for begin in [BEGIN, b"\x1b]1337;MultipartFile=inline=1\x07", BEGIN] {
        let before = term.image_progress();
        term.parse(begin);
        assert!(term.image_progress().is_some() && term.image_progress() != before);
        term.parse(&chunk(30_000));
        assert!(room.used() < 40_000, "{}", room.used());
    }
}

#[test]
fn sessions_that_send_at_once_share_one_room() {
    let room = room();
    let mut terms: Vec<_> = (0..10).map(|_| terminal(&room)).collect();
    let mut refused = 0;
    for _ in 0..4 {
        for term in &mut terms {
            term.parse(if term.image_progress().is_none() { BEGIN } else { b"" });
            refused += usize::from(answers(term, &chunk(200_000)).contains(";EFBIG:"));
            assert!(room.used() <= DEFAULT_IMAGE_BYTES, "{}", room.used());
        }
    }
    assert!(refused > 0, "the program is told that there is no room");
    drop(terms);
    assert_eq!(room.used(), 0);
}

#[test]
fn a_new_image_makes_the_oldest_pictures_go_whatever_session_has_them() {
    let room = room();
    let album = room.album();
    let mut other = terminal(&room);
    assert_eq!(other.parse_step(&image(100)).1, Some(Pause::Image));
    let job = other.take_image_job().unwrap();
    let (key, picture) = other.image_decoded(job.run()).unwrap();
    album.keep(key, picture);
    assert!(album.has(key) && album.bytes() == 40_000);
    let evictions = room.evictions();
    let mut others: Vec<_> = (0..3).map(|_| terminal(&room)).collect();
    for term in &mut others {
        term.parse(BEGIN);
        term.parse(&chunk(600_000));
    }
    assert!(!album.has(key) && room.evictions() > evictions);
    assert!(room.used() <= DEFAULT_IMAGE_BYTES);
}

/// An image of `side` by `side` pixels.
fn image(side: usize) -> Vec<u8> {
    let text = STANDARD.encode(vec![200; side * side * 4]);
    format!("\x1b_Ga=T,s={side},v={side};{text}\x1b\\").into_bytes()
}

#[test]
fn one_image_may_send_two_thirds_of_the_room_whatever_its_protocol() {
    let limit = room().source_limit();
    assert_eq!(limit, 1_024 * 1_024);
    // The kitty graphics protocol: the bytes, and the program is told.
    for (bytes, answer) in [(limit, "ENODATA:"), (limit + 1, "EFBIG:Too much data")] {
        let mut term = terminal(&room());
        term.parse(b"\x1b_Ga=T,i=1,s=5000,v=5000,m=1;\x1b\\");
        let mut told = String::new();
        for part in vec![7; bytes].chunks(90_000) {
            told += &answers(&mut term, &chunk(part.len()));
        }
        told += &answers(&mut term, b"\x1b_Gm=0;\x1b\\");
        assert!(told.starts_with(&format!("\x1b_Gi=1;{answer}")), "{bytes} bytes: {told}");
        assert_eq!(told.matches("\x1b_G").count(), 1, "{told}");
    }
    // Sixel: the bytes between its introducer and its end.
    for (bytes, shown) in [(limit - 10, 1), (limit + 1, 0)] {
        let mut term = terminal(&room());
        let data = "!9~$".repeat(bytes / 4) + &"~".repeat(bytes % 4);
        term.parse(format!("\x1bPq{data}\x1b\\ok").as_bytes());
        assert_eq!(term.image_placements().len(), shown, "{bytes} bytes");
        assert!(term.dump().contains("ok"));
    }
    // iTerm2: the whole sequence for `File`, the file for `MultipartFile`.
    for (side, whole, parts) in [(850, 1, 1), (1_000, 0, 1), (1_040, 0, 0)] {
        let file = png(side);
        let mut term = terminal(&room());
        term.parse(format!("\x1b]1337;File=inline=1:{}\x07", STANDARD.encode(&file)).as_bytes());
        let is_whole = STANDARD.encode(&file).len() < MAX_OSC_BYTES;
        assert_eq!((term.image_placements().len(), is_whole), (whole, whole == 1), "{side}");
        let mut term = terminal(&room());
        term.parse(in_parts("inline=1", &file).as_bytes());
        assert_eq!(term.image_placements().len(), parts, "{side}, {} bytes", file.len());
    }
}

#[test]
fn an_inline_image_comes_whole_or_in_parts() {
    let file = png(30);
    let whole = format!("\x1b]1337;File=inline=1;width=4:{}\x07", STANDARD.encode(&file));
    let [mut one, mut other] = [terminal(&room()), terminal(&room())];
    one.parse(whole.as_bytes());
    other.parse(in_parts("name=eA==;size=3;inline=1;width=4", &file).as_bytes());
    assert_eq!(one.image_placements()[0].size, (40, 40));
    assert_eq!(one.dump(), other.dump());
}

#[test]
fn parts_of_nothing_to_show_are_dropped() {
    let room = room();
    let mut term = terminal(&room);
    let file = png(30);
    term.parse(in_parts("inline=0", &file).as_bytes());
    term.parse(b"\x1b]1337;FilePart=AAAA\x07\x1b]1337;FileEnd\x07");
    // One that is cancelled, and one that is broken, are lost whole.
    let sent = in_parts("inline=1", &file);
    term.parse(sent.replacen('\x07', "\x07\x1b]1337;FilePart=AAAA\x18", 1).as_bytes());
    term.parse(sent.replacen("FilePart=", "FilePart=*", 1).as_bytes());
    assert_eq!(term.image_placements(), []);
    // The next one is not.
    term.parse(format!("{sent}end").as_bytes());
    assert_eq!(term.image_placements().len(), 1);
    assert!(term.dump().contains("end"));
}
