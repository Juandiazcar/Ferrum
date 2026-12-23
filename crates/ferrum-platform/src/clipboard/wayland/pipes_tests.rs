//! Transfers through fake pipes of good, slow, dead and hostile programs.

use std::cell::RefCell;
use std::collections::VecDeque;
use std::io;
use std::rc::Rc;

use super::*;

/// A pipe in memory: what is in it, how much fits, whether the other end is closed.
#[derive(Debug, Clone, Default)]
struct Pipe(Rc<RefCell<Inner>>);

#[derive(Debug, Default)]
struct Inner {
    bytes: VecDeque<u8>,
    room: usize,
    is_closed: bool,
}

impl Read for Pipe {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        let mut inner = self.0.borrow_mut();
        if inner.bytes.is_empty() && !inner.is_closed {
            return Err(ErrorKind::WouldBlock.into());
        }
        inner.bytes.read(buffer)
    }
}

impl Write for Pipe {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        let mut inner = self.0.borrow_mut();
        if inner.is_closed {
            return Err(ErrorKind::BrokenPipe.into());
        }
        if inner.room == 0 {
            return Err(ErrorKind::WouldBlock.into());
        }
        let count = bytes.len().min(inner.room);
        inner.room -= count;
        inner.bytes.extend(&bytes[..count]);
        Ok(count)
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

impl Pipe {
    fn give(&self, bytes: &[u8]) {
        self.0.borrow_mut().bytes.extend(bytes);
    }

    fn close(&self) {
        self.0.borrow_mut().is_closed = true;
    }
}

type Fakes = Pipes<Pipe, Pipe>;

#[test]
fn a_slow_owner_is_waited_for_and_a_fast_one_read_meanwhile() {
    let (now, mut pipes) = (Instant::now(), Fakes::default());
    let (slow, fast) = (Pipe::default(), Pipe::default());
    pipes.read(1, (Format::PlainUtf8, slow.clone()), now);
    pipes.read(2, (Format::Png, fast.clone()), now);
    slow.give(b"he");
    fast.give(b"png");
    fast.close();
    assert_eq!(pipes.turn(now), [(2, Content::Png(b"png".into()))]);
    slow.give(b"llo");
    slow.close();
    assert_eq!(pipes.turn(now), [(1, Content::Text("hello".into()))]);
    assert_eq!(pipes.deadline(), None, "no timer at rest");
}

#[test]
fn a_read_ends_at_its_deadline_even_when_it_drips() {
    let (now, mut pipes) = (Instant::now(), Fakes::default());
    let owner = Pipe::default();
    pipes.read(1, (Format::Utf8, owner.clone()), now);
    owner.give(b"drip");
    assert_eq!(pipes.turn(now + READ_TIMEOUT / 2), []);
    assert_eq!(pipes.deadline(), Some(now + READ_TIMEOUT));
    owner.give(b"drip");
    assert_eq!(pipes.turn(now + READ_TIMEOUT), [(1, Content::Failed)]);
}

/// A pipe that always has more to read, as fast as it is read.
struct Endless;

impl Read for Endless {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        buffer.fill(b'x');
        Ok(buffer.len())
    }
}

#[test]
fn an_endless_owner_gets_a_part_of_each_turn_and_is_stopped_at_the_limit() {
    let now = Instant::now();
    let mut pipes = Pipes::<Endless, Pipe>::default();
    pipes.read(1, (Format::Utf8, Endless), now);
    let turns = MAX_READ_BYTES / TURN_BYTES;
    assert!((0..turns).all(|_| pipes.turn(now).is_empty()), "a bounded part each turn");
    assert_eq!(pipes.turn(now), [(1, Content::Failed)]);
}

#[test]
fn a_text_is_written_as_the_reader_makes_room() {
    let (now, mut pipes) = (Instant::now(), Fakes::default());
    let reader = Pipe::default();
    reader.0.borrow_mut().room = 3;
    pipes.write(reader.clone(), "hello".into(), now);
    assert_eq!(pipes.outgoing.len(), 1);
    assert_eq!(pipes.deadline(), Some(now + SEND_TIMEOUT));
    reader.0.borrow_mut().room = 9;
    assert_eq!(pipes.turn(now), []);
    assert_eq!(reader.0.borrow().bytes, b"hello");
    assert_eq!(pipes.deadline(), None, "closed at once");
}

#[test]
fn readers_that_stop_or_leave_are_dropped_and_only_so_many_are_served() {
    let (now, mut pipes) = (Instant::now(), Fakes::default());
    let gone = Pipe::default();
    gone.close();
    pipes.write(gone, "x".into(), now);
    assert_eq!(pipes.outgoing.len(), 0);
    for _ in 0..=MAX_SENDS {
        pipes.write(Pipe::default(), "x".into(), now);
    }
    assert_eq!(pipes.outgoing.len(), MAX_SENDS);
    pipes.turn(now + SEND_TIMEOUT);
    assert_eq!(pipes.deadline(), None);
}

#[test]
fn only_so_many_reads_wait_and_a_lost_connection_fails_them() {
    let (now, mut pipes) = (Instant::now(), Fakes::default());
    for token in 0..8 {
        assert!(pipes.can_read());
        pipes.read(token, (Format::Utf8, Pipe::default()), now);
    }
    assert!(!pipes.can_read());
    assert_eq!(pipes.fail().len(), MAX_READS);
}
