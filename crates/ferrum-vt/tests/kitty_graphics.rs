//! The kitty graphics protocol subset (FR-TERM-012): transmission, answers, placement, deletion,
//! and what hostile input gets.

#![allow(clippy::unwrap_used, reason = "test code: a failed expectation is a failed test")]

use std::io::Write as _;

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
            self.0.push_str(&bytes.escape_ascii().to_string());
        }
    }
}

/// 10 columns by 5 rows of 10 x 20 pixels.
fn terminal() -> Terminal<Replies> {
    let scrollback = Scrollback::new(ScrollbackConfig::new(100, 1_024).unwrap());
    let mut term = Terminal::new(Size::new(10, 5), scrollback, Replies::default());
    term.set_image_room(&ImageRoom::new(DEFAULT_IMAGE_BYTES));
    term
}

/// Feeds `bytes` and returns the answers, without the `ESC _ G` and `ESC \` around each.
fn answers(term: &mut Terminal<Replies>, bytes: &str) -> Vec<String> {
    term.sink_mut().0.clear();
    term.parse(bytes.as_bytes());
    let all = std::mem::take(&mut term.sink_mut().0);
    let answers = all.split("\\x1b\\\\").filter(|answer| !answer.is_empty());
    answers.map(|answer| answer.trim_start_matches("\\x1b_G").to_owned()).collect()
}

fn command(control: &str, bytes: &[u8]) -> String {
    format!("\x1b_G{control};{}\x1b\\", STANDARD.encode(bytes))
}

/// `a=T` and the pixels of an RGBA image.
fn image(control: &str, width: usize, height: usize) -> String {
    let control = format!("a=T,s={width},v={height},{control}");
    command(&control, &vec![200; width * height * 4])
}

fn delete(term: &mut Terminal<Replies>, control: &str) -> usize {
    assert_eq!(answers(term, &format!("\x1b_Ga=d,{control}\x1b\\")), [""; 0]);
    term.image_placements().len()
}

/// Row on the screen, column, columns and rows of every placement.
fn places(term: &Terminal<Replies>) -> Vec<(u64, u16, u16, u16)> {
    let first = term.screen_line(0);
    term.image_placements().iter().map(|p| (p.line - first, p.col, p.cols, p.rows)).collect()
}

fn cursor(term: &Terminal<Replies>) -> (usize, usize) {
    (term.cursor().y, term.cursor().x)
}

#[test]
fn an_image_in_every_format_is_answered_and_shown() {
    let mut png = Vec::new();
    let mut encoder = png::Encoder::new(&mut png, 2, 1);
    encoder.set_color(png::ColorType::Rgb);
    encoder.write_header().unwrap().write_image_data(&[9; 6]).unwrap();
    let mut zlib = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::default());
    zlib.write_all(&[7; 8]).unwrap();
    let cases = [
        command("a=T,i=5,s=2,v=1", &[1; 8]),
        command("a=T,i=5,f=24,s=2,v=1", &[1; 6]),
        command("a=T,i=5,f=100", &png),
        command("a=T,i=5,o=z,s=2,v=1", &zlib.finish().unwrap()),
    ];
    for case in cases {
        let mut term = terminal();
        assert_eq!(answers(&mut term, &case), ["i=5;OK"], "{case}");
        assert_eq!(term.image_placements()[0].size, (2, 1));
    }
}

#[test]
fn an_image_in_chunks_is_shown_where_the_cursor_is_at_the_last_one() {
    let mut term = terminal();
    let whole = STANDARD.encode([5; 2 * 2 * 4]);
    let (first, second) = whole.split_at(8);
    assert_eq!(answers(&mut term, &format!("\x1b_Ga=T,i=1,s=2,v=2,m=1;{first}\x1b\\")), [""; 0]);
    assert_eq!(answers(&mut term, "\x1b[3;4H"), [""; 0]);
    assert_eq!(answers(&mut term, &format!("\x1b_Gm=0;{second}\x1b\\")), ["i=1;OK"]);
    assert_eq!(places(&term), [(2, 3, 1, 1)]);
}

#[test]
fn the_cursor_moves_past_the_image_unless_told_not_to() {
    let mut term = terminal();
    term.parse(image("", 30, 40).as_bytes());
    assert_eq!((places(&term), cursor(&term)), (vec![(0, 0, 3, 2)], (1, 3)));
    let mut term = terminal();
    term.parse(image("C=1", 30, 40).as_bytes());
    assert_eq!(cursor(&term), (0, 0));
    let mut term = terminal();
    term.parse(format!("\x1b[5;1H{}", image("", 30, 60)).as_bytes());
    assert_eq!((places(&term), cursor(&term)), (vec![(2, 0, 3, 3)], (4, 3)), "the screen scrolled");
}

#[test]
fn the_area_and_the_source_rectangle_scale_the_image() {
    let shape = |control: &str| {
        let mut term = terminal();
        term.parse(image(control, 20, 20).as_bytes());
        let p = &term.image_placements()[0];
        ((p.cols, p.rows), p.size, p.offset, p.source)
    };
    let all = [0, 0, 20, 20];
    assert_eq!(shape("c=4"), ((4, 2), (40, 40), (0, 0), all));
    assert_eq!(shape("r=3"), ((6, 3), (60, 60), (0, 0), all));
    assert_eq!(shape("c=4,r=1"), ((4, 1), (20, 20), (10, 0), all), "pillars at both sides");
    assert_eq!(shape("x=15,y=5,w=50,h=5"), ((1, 1), (5, 5), (0, 0), [15, 5, 5, 5]));
    assert_eq!(shape("X=5,Y=99"), ((3, 2), (20, 20), (5, 19), all), "offsets stay in a cell");
}

#[test]
fn an_image_is_kept_by_id_and_shown_again() {
    let mut term = terminal();
    let transmit = command("i=3,s=1,v=1", &[0; 4]);
    assert_eq!(answers(&mut term, &transmit), ["i=3;OK"]);
    assert_eq!(term.image_placements(), []);
    let show = "\x1b_Ga=p,i=3,p=7,C=1\x1b\\";
    assert_eq!(answers(&mut term, show), ["i=3,p=7;OK"]);
    assert_eq!(answers(&mut term, &format!("\x1b[2;2H{show}")), ["i=3,p=7;OK"]);
    assert_eq!(places(&term), [(1, 1, 1, 1)], "the same placement moved");
    assert_eq!(answers(&mut term, "\x1b_Ga=p,i=3,C=1\x1b\\"), ["i=3;OK"]);
    assert_eq!(term.image_placements().len(), 2);
    assert_eq!(answers(&mut term, &transmit), ["i=3;OK"]);
    assert_eq!(term.image_placements(), [], "a new image under the id replaces the old one");
}

#[test]
fn an_image_number_gets_an_id_of_its_own() {
    let mut term = terminal();
    assert_eq!(answers(&mut term, &command("i=1,s=1,v=1", &[0; 4])), ["i=1;OK"]);
    let numbered = command("I=13,s=1,v=1", &[0; 4]);
    assert_eq!(answers(&mut term, &numbered), ["i=2,I=13;OK"]);
    assert_eq!(answers(&mut term, &numbered), ["i=3,I=13;OK"]);
    assert_eq!(answers(&mut term, "\x1b_Ga=p,I=13\x1b\\"), ["i=3,I=13;OK"], "the newest");
}

#[test]
fn a_query_answers_and_keeps_nothing() {
    let mut term = terminal();
    assert_eq!(answers(&mut term, "\x1b_Gi=31,s=1,v=1,a=q,t=d,f=24;AAAA\x1b\\"), ["i=31;OK"]);
    let missing = answers(&mut term, "\x1b_Ga=p,i=31\x1b\\");
    assert!(missing[0].starts_with("i=31;ENOENT:"), "{missing:?}");
}

#[test]
fn what_is_not_supported_or_wrong_is_answered_with_its_code() {
    let cases = [
        ("a=T,i=1,I=2,s=1,v=1;AAAA", "i=1,I=2;EINVAL:"),
        ("a=T,i=1,t=f;L2V0Yy9wYXNzd2Q=", "i=1;EBADF:"),
        ("a=T,i=1,t=t;L3RtcC94", "i=1;EBADF:"),
        ("a=q,i=1,t=s,s=1,v=1;L3g=", "i=1;EBADF:"),
        ("a=T,i=1,f=16;AAAA", "i=1;EINVAL:"),
        ("a=T,i=1,o=x;AAAA", "i=1;EINVAL:"),
        ("a=T,i=1,U=1,s=1,v=1;AAAAAA==", "i=1;EINVAL:"),
        ("a=p,i=1,P=1,Q=1", "i=1;ENOENT:"),
        ("a=f,i=1;AAAA", "i=1;EINVAL:"),
        ("a=T,i=1,s=1,v=1;A*AA", "i=1;EINVAL:"),
        ("a=T,i=1,s=2,v=2;AAAA", "i=1;ENODATA:"),
        ("a=T,i=1,s=100000,v=100000;AAAA", "i=1;EINVAL:"),
        ("a=T,i=1;AAAA", "i=1;E"),
        ("a=T,i=1,f=100;AAAAAAAAAAAAAAAA", "i=1;EBADMSG:"),
        ("a=T,i=1,s=1,v=1,x=1;AAAAAA==", "i=1;EINVAL:"),
    ];
    for (case, expected) in cases {
        let mut term = terminal();
        let answer = answers(&mut term, &format!("\x1b_G{case}\x1b\\"));
        assert!(answer.len() == 1 && answer[0].starts_with(expected), "{case}: {answer:?}");
        assert_eq!(term.image_placements(), [], "{case}");
    }
}

#[test]
fn a_program_chooses_how_much_it_is_told() {
    let mut term = terminal();
    let good = |control: &str| command(&format!("s=1,v=1,{control}"), &[0; 4]);
    assert_eq!(answers(&mut term, &good("")), [""; 0], "no id, no answer");
    assert_eq!(answers(&mut term, &good("i=1,q=1")), [""; 0]);
    assert_eq!(answers(&mut term, "\x1b_Ga=p,i=9,q=1\x1b\\").len(), 1);
    assert_eq!(answers(&mut term, "\x1b_Ga=p,i=9,q=2\x1b\\"), [""; 0]);
}

#[test]
fn a_refused_image_is_answered_once_and_the_rest_of_it_dropped() {
    let mut term = terminal();
    let first = answers(&mut term, "\x1b_Ga=T,i=1,t=f,m=1;AAAA\x1b\\");
    assert_eq!(first.len(), 1);
    assert_eq!(answers(&mut term, "\x1b_Gm=1;AAAA\x1b\\\x1b_Gm=0;AAAA\x1b\\"), [""; 0]);
    assert_eq!(answers(&mut term, &image("i=2", 1, 1)), ["i=2;OK"], "and the next one is fine");
}

#[test]
fn a_program_cannot_send_more_than_the_limit() {
    let mut term = terminal();
    assert_eq!(answers(&mut term, "\x1b_Ga=T,i=1,s=1,v=1,m=1;\x1b\\"), [""; 0]);
    let part = format!("\x1b_Gm=1;{}\x1b\\", "A".repeat(1_000_000));
    let told: Vec<String> = (0..40).flat_map(|_| answers(&mut term, &part)).collect();
    assert_eq!(told, ["i=1;EFBIG:Too much data"]);
    // In one string: it stops at the limit of a string, and that is an answer too.
    let whole = format!("\x1b_Ga=T,i=2,s=1,v=1;{}\x1b\\end", "A".repeat(MAX_OSC_BYTES));
    assert_eq!(answers(&mut term, &whole), ["i=2;EFBIG:Too much data"]);
    assert!(term.dump().contains("|end"));
}

#[test]
fn deleting_gives_an_unfinished_image_up() {
    let mut term = terminal();
    term.parse(b"\x1b_Ga=T,i=1,s=1,v=1,m=1;AAAA\x1b\\");
    delete(&mut term, "d=a");
    assert_eq!(term.parse_step(b"\x1b_Gm=0;AAA=\x1b\\").1, Some(Pause::Image), "a new image");
}

/// Three images of one cell: `(id, placement, row, column, z)`.
fn three() -> Terminal<Replies> {
    let mut term = terminal();
    for (id, p, row, col, z) in [(1, 4, 1, 1, 0), (2, 5, 2, 2, -1), (3, 6, 2, 3, 7)] {
        let show = image(&format!("i={id},p={p},z={z},C=1,q=1"), 10, 20);
        term.parse(format!("\x1b[{row};{col}H{show}").as_bytes());
    }
    term
}

#[test]
fn placements_are_deleted_by_every_criterion() {
    let cases = [
        ("d=a", 0),
        ("d=i,i=2", 2),
        ("d=i,i=2,p=9", 3),
        ("d=i,i=2,p=5", 2),
        ("d=i", 3),
        ("d=n,I=1", 3),
        ("d=c", 2),
        ("d=p,x=2,y=2", 2),
        ("d=q,x=2,y=2,z=0", 3),
        ("d=q,x=2,y=2,z=-1", 2),
        ("d=r,x=1,y=2", 1),
        ("d=x,x=1", 2),
        ("d=y,y=2", 1),
        ("d=z,z=7", 2),
        ("d=f", 3),
    ];
    for (control, left) in cases {
        assert_eq!(delete(&mut three(), control), left, "{control}");
    }
}

#[test]
fn a_capital_letter_frees_the_image_too() {
    let show = "\x1b_Ga=p,i=2\x1b\\";
    let mut term = three();
    delete(&mut term, "d=i,i=2");
    assert_eq!(answers(&mut term, show), ["i=2;OK"]);
    delete(&mut term, "d=I,i=2");
    assert!(answers(&mut term, show)[0].contains("ENOENT"));
    delete(&mut term, "d=A");
    assert!(answers(&mut term, "\x1b_Ga=p,i=1\x1b\\")[0].contains("ENOENT"));
}

#[test]
fn placements_are_listed_from_the_bottom_to_the_top() {
    let mut term = three();
    term.parse(image("i=9,z=-1,q=1", 1, 1).as_bytes());
    term.parse(image("i=8,z=-1,q=1", 1, 1).as_bytes());
    let order: Vec<i32> = term.image_placements().iter().map(|p| p.z).collect();
    assert_eq!(order, [-1, -1, -1, 0, 7]);
}

#[test]
fn text_and_erases_leave_a_kitty_image_and_clearing_the_screen_removes_it() {
    let mut term = terminal();
    term.parse(image("i=1,q=1", 30, 40).as_bytes());
    term.parse(b"\x1b[Hxxxx\x1b[2;1H\x1b[K\x1b[J");
    assert_eq!(places(&term), [(0, 0, 3, 2)]);
    term.parse(b"\x1b[2J");
    assert_eq!(term.image_placements(), []);
    assert_eq!(answers(&mut term, "\x1b_Ga=p,i=1\x1b\\"), ["i=1;OK"], "its pixels are kept");
}

#[test]
fn an_unknown_apc_string_and_images_switched_off_do_nothing() {
    let mut term = terminal();
    assert_eq!(answers(&mut term, "\x1b_Xa=T,i=1;AAAA\x1b\\a\x1b_Gi=1,;=;\x18b"), [""; 0]);
    term.set_image_room(&ImageRoom::new(0));
    assert_eq!(answers(&mut term, "\x1b_Gi=31,s=1,v=1,a=q,f=24;AAAA\x1b\\c"), [""; 0]);
    assert!(term.dump().contains("|abc"), "{}", term.dump());
    assert_eq!(term.image_version(), 0);
}
