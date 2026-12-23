//! Reading a selection from good, slow, dead and hostile owners.

use std::time::Duration;

use super::super::fake::{ATOMS, Fake, PLAIN_UTF8, PNG, STRING, UTF8};
use super::super::{PART_BYTES, Value};
use super::*;

struct Reader {
    server: Fake,
    fetches: Fetches,
    now: Instant,
}

impl Reader {
    fn new() -> Self {
        Self { server: Fake::default(), fetches: Fetches::default(), now: Instant::now() }
    }

    fn start(&mut self, token: u64, images: Images) -> Option<Content> {
        let to = (token, ATOMS.clipboard);
        self.fetches.start((&mut self.server, &ATOMS), to, images, self.now)
    }

    /// The owner answers the last question with `value` of type `kind`.
    fn give(&mut self, kind: Atom, value: Value<'_>) -> Option<Finished> {
        let (window, _, target) = *self.server.asked.last().unwrap();
        self.server.set(window, kind, value);
        let answer = Answer { window, target, property: ATOMS.transfer };
        self.fetches.answered((&mut self.server, &ATOMS), answer)
    }

    /// The owner (or, without one, the server) refuses the last question.
    fn refuse(&mut self) -> Option<Finished> {
        let (window, _, target) = *self.server.asked.last().unwrap();
        let answer = Answer { window, target, property: NONE };
        self.fetches.answered((&mut self.server, &ATOMS), answer)
    }

    fn part(&mut self, bytes: &[u8]) -> Option<Finished> {
        let (window, _, target) = *self.server.asked.last().unwrap();
        self.server.set(window, target, Value::Bytes(bytes));
        self.fetches.part((&mut self.server, &ATOMS), window)
    }

    fn asked(&self) -> Atom {
        self.server.asked.last().unwrap().2
    }
}

#[test]
fn a_text_is_read_in_the_best_format_listed() {
    let mut reader = Reader::new();
    assert_eq!(reader.start(7, Images::Accepted), None);
    assert_eq!(reader.asked(), ATOMS.targets);
    let listed = [ATOMS.targets, PNG, STRING, UTF8, 999];
    assert_eq!(reader.give(ATOMS.atom, Value::Words(&listed)), None);
    assert_eq!(reader.asked(), UTF8, "text before the image");
    let read = reader.give(UTF8, Value::Bytes("añ".as_bytes()));
    assert_eq!(read, Some((7, Content::Text("añ".into()))));
    assert!(reader.server.open.is_empty(), "its window is gone");
    assert_eq!(reader.fetches.deadline(), None, "no timer at rest");
}

#[test]
fn an_image_is_read_only_when_accepted() {
    let mut reader = Reader::new();
    reader.start(1, Images::Accepted);
    reader.give(ATOMS.atom, Value::Words(&[PNG]));
    assert_eq!(reader.asked(), PNG);
    assert_eq!(reader.give(PNG, Value::Bytes(b"png")), Some((1, Content::Png(b"png".into()))));
    reader.start(2, Images::Refused);
    let read = reader.give(ATOMS.atom, Value::Words(&[PNG]));
    assert_eq!(read, Some((2, Content::Empty)));
}

#[test]
fn without_a_list_each_format_is_tried_and_without_an_owner_it_is_empty() {
    let mut reader = Reader::new();
    reader.start(1, Images::Refused);
    assert_eq!(reader.refuse(), None);
    assert_eq!(reader.asked(), PLAIN_UTF8);
    reader.refuse();
    reader.refuse();
    reader.refuse();
    assert_eq!(reader.asked(), STRING);
    let read = reader.give(STRING, Value::Bytes(&[0xf1]));
    assert_eq!(read, Some((1, Content::Text("ñ".into()))));
    reader.start(2, Images::Accepted);
    let read = (0..6).find_map(|_| reader.refuse());
    assert_eq!(read, Some((2, Content::Empty)), "nobody owns it");
}

#[test]
fn a_format_listed_and_then_refused_is_a_failure() {
    let mut reader = Reader::new();
    reader.start(1, Images::Refused);
    reader.give(ATOMS.atom, Value::Words(&[UTF8]));
    assert_eq!(reader.refuse(), Some((1, Content::Failed)));
}

#[test]
fn a_long_text_comes_in_parts() {
    let mut reader = Reader::new();
    reader.start(1, Images::Refused);
    reader.give(ATOMS.atom, Value::Words(&[UTF8]));
    let deleted = reader.server.deleted;
    assert_eq!(reader.give(ATOMS.incr, Value::Words(&[10])), None);
    assert_eq!(reader.server.deleted, deleted + 1, "the owner is told to start");
    let part = vec![b'x'; PART_BYTES];
    assert_eq!(reader.part(&part), None);
    assert_eq!(reader.part(&part), None);
    assert_eq!(reader.server.deleted, deleted + 3, "each part is taken");
    assert_eq!(reader.part(&[]), Some((1, Content::Text("x".repeat(2 * PART_BYTES)))));
}

/// A dead owner costs its own read only, and only until its deadline; its late answer reaches no
/// other read.
#[test]
fn a_read_ends_at_its_deadline_and_a_late_answer_is_ignored() {
    let mut reader = Reader::new();
    let start = reader.now;
    reader.start(1, Images::Refused);
    let (dead, _, target) = *reader.server.asked.last().unwrap();
    reader.now += Duration::from_secs(1);
    reader.start(2, Images::Refused);
    assert_eq!(reader.fetches.deadline(), Some(start + READ_TIMEOUT));
    let over = reader.fetches.expire(&mut reader.server, start + READ_TIMEOUT);
    assert_eq!(over, [(1, Content::Failed)]);
    let late = Answer { window: dead, target, property: ATOMS.transfer };
    assert_eq!(reader.fetches.answered((&mut reader.server, &ATOMS), late), None);
    reader.give(ATOMS.atom, Value::Words(&[UTF8]));
    let read = reader.give(UTF8, Value::Bytes(b"ok"));
    assert_eq!(read, Some((2, Content::Text("ok".into()))));
}

/// An owner that drips parts for ever is stopped by the deadline: parts do not extend it.
#[test]
fn parts_do_not_extend_the_deadline() {
    let mut reader = Reader::new();
    let start = reader.now;
    reader.start(1, Images::Refused);
    reader.give(ATOMS.atom, Value::Words(&[UTF8]));
    reader.give(ATOMS.incr, Value::Words(&[1]));
    reader.now += READ_TIMEOUT;
    reader.part(b"x");
    assert_eq!(reader.fetches.deadline(), Some(start + READ_TIMEOUT));
}

#[test]
fn an_owner_that_sends_too_much_is_refused() {
    let mut reader = Reader::new();
    reader.start(1, Images::Refused);
    reader.give(ATOMS.atom, Value::Words(&[UTF8]));
    let size = u32::try_from(MAX_READ_BYTES + 1).unwrap();
    let read = reader.give(ATOMS.incr, Value::Words(&[size]));
    assert_eq!(read, Some((1, Content::Failed)), "it says so itself");
    // One that lies about its size: the bytes that came count, those of other reads too.
    reader.start(2, Images::Refused);
    reader.give(ATOMS.atom, Value::Words(&[UTF8]));
    reader.give(ATOMS.incr, Value::Words(&[1]));
    assert_eq!(reader.part(&vec![b'x'; MAX_READ_BYTES - 1]), None);
    assert_eq!(reader.fetches.room(), 1);
    assert_eq!(reader.part(b"xx"), Some((2, Content::Failed)));
    assert_eq!(reader.fetches.room(), MAX_READ_BYTES);
}

#[test]
fn only_so_many_reads_wait_and_a_lost_connection_fails_them() {
    let mut reader = Reader::new();
    let max = u64::try_from(MAX_READS).unwrap();
    assert!((0..max).all(|token| reader.start(token, Images::Refused).is_none()));
    assert_eq!(reader.start(max, Images::Refused), Some(Content::Failed));
    let failed = reader.fetches.fail();
    assert_eq!(failed.len(), MAX_READS);
    assert!(failed.iter().all(|(_, content)| *content == Content::Failed));
    assert_eq!(reader.fetches.deadline(), None);
}
