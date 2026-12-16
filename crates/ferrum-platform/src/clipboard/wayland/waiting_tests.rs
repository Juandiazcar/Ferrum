//! Real pipes of which another program keeps a copy of Ferrum's end: however a transfer ends,
//! nothing of it may end a wait afterwards (`NFR-PERF-06`).

use std::io::{PipeReader, PipeWriter, pipe};
use std::os::unix::net::UnixStream;
use std::time::Instant;

use rustix::event::{PollFd, PollFlags, Timespec, poll};

use super::super::pipes::Pipes;
use super::*;
use crate::clipboard::format::Format;
use crate::clipboard::{Content, MAX_READ_BYTES, MAX_SENDS, READ_TIMEOUT, SEND_TIMEOUT};

/// More than a pipe holds.
const LONG: usize = 1 << 20;

struct Rig {
    waiting: Waiting,
    pipes: Pipes<Pipe, Pipe>,
    now: Instant,
    /// Both ends of a silent connection.
    _connection: (UnixStream, UnixStream),
}

impl Rig {
    fn new() -> Self {
        let connection = UnixStream::pair().unwrap();
        let waiting = Waiting::new(&connection.0).unwrap();
        Self { waiting, pipes: Pipes::default(), now: Instant::now(), _connection: connection }
    }

    /// Whether a wait ends before its short timeout.
    fn is_ready(&self) -> bool {
        let timeout = Timespec { tv_sec: 0, tv_nsec: 20_000_000 };
        poll(&mut [PollFd::new(&self.waiting, PollFlags::IN)], Some(&timeout)).unwrap() > 0
    }

    /// Another program reads `length` bytes of Ferrum's: its end, and its copy of Ferrum's.
    fn send(&mut self, length: usize) -> (PipeReader, PipeWriter) {
        let (theirs, ours) = pipe().unwrap();
        let copy = ours.try_clone().unwrap();
        let ours = self.waiting.pipe(ours.into(), EventFlags::OUT).unwrap();
        self.pipes.write(ours, "x".repeat(length).into(), self.now);
        (theirs, copy)
    }

    /// Ferrum reads from another program: its end, and its copy of Ferrum's.
    fn receive(&mut self) -> (PipeWriter, PipeReader) {
        let (ours, theirs) = pipe().unwrap();
        let copy = ours.try_clone().unwrap();
        let ours = self.waiting.pipe(ours.into(), EventFlags::IN).unwrap();
        self.pipes.read(1, (Format::Utf8, ours), self.now);
        (theirs, copy)
    }
}

/// Makes room in a full pipe.
fn drain(theirs: &mut PipeReader) {
    rustix::io::ioctl_fionbio(&*theirs, true).unwrap();
    let error = theirs.read_to_end(&mut Vec::new()).unwrap_err();
    assert_eq!(error.kind(), io::ErrorKind::WouldBlock);
}

#[test]
fn a_text_that_was_given_ends_no_wait() {
    let mut rig = Rig::new();
    let _kept = rig.send(1);
    assert_eq!(rig.pipes.deadline(), None);
    assert!(!rig.is_ready());
}

#[test]
fn a_text_whose_reader_left_ends_no_wait() {
    let mut rig = Rig::new();
    let (theirs, _copy) = rig.send(LONG);
    assert!(!rig.is_ready(), "full: nothing to do yet");
    drop(theirs);
    assert!(rig.is_ready(), "a pipe in use is waited for");
    rig.pipes.turn(rig.now);
    assert_eq!(rig.pipes.deadline(), None);
    assert!(!rig.is_ready());
}

#[test]
fn a_text_not_read_in_time_ends_no_wait() {
    let mut rig = Rig::new();
    let (mut theirs, _copy) = rig.send(LONG);
    rig.pipes.turn(rig.now + SEND_TIMEOUT);
    assert_eq!(rig.pipes.deadline(), None);
    drain(&mut theirs);
    assert!(!rig.is_ready());
}

#[test]
fn a_text_refused_among_too_many_ends_no_wait() {
    let mut rig = Rig::new();
    let _served: Vec<_> = (0..MAX_SENDS).map(|_| rig.send(LONG)).collect();
    let (mut theirs, _copy) = rig.send(LONG);
    drain(&mut theirs);
    assert!(!rig.is_ready());
}

#[test]
fn a_content_that_was_read_ends_no_wait() {
    let mut rig = Rig::new();
    let (mut theirs, _copy) = rig.receive();
    theirs.write_all(b"hello").unwrap();
    drop(theirs);
    assert!(rig.is_ready(), "a pipe in use is waited for");
    assert_eq!(rig.pipes.turn(rig.now), [(1, Content::Text("hello".into()))]);
    assert!(!rig.is_ready());
}

#[test]
fn a_read_that_failed_ends_no_wait() {
    let ends: [fn(&mut Rig) -> Vec<_>; 2] =
        [|rig| rig.pipes.turn(rig.now + READ_TIMEOUT), |rig| rig.pipes.fail()];
    for end in ends {
        let mut rig = Rig::new();
        let (mut theirs, _copy) = rig.receive();
        assert_eq!(end(&mut rig), [(1, Content::Failed)]);
        theirs.write_all(b"late").unwrap();
        assert!(!rig.is_ready());
    }
}

#[test]
fn a_content_that_is_too_large_ends_no_wait() {
    let mut rig = Rig::new();
    let (mut theirs, _copy) = rig.receive();
    let part = [b'x'; 4_096]; // fits an empty pipe
    let mut finished = Vec::new();
    for _ in 0..=MAX_READ_BYTES / part.len() {
        theirs.write_all(&part).unwrap();
        finished.extend(rig.pipes.turn(rig.now));
    }
    assert_eq!(finished, [(1, Content::Failed)]);
    theirs.write_all(&part).unwrap();
    assert!(!rig.is_ready());
}

#[test]
fn transfers_cut_by_a_lost_connection_or_never_started_end_no_wait() {
    let mut rig = Rig::new();
    let (mut reader, _copy) = rig.send(LONG);
    let (mut writer, _other) = rig.receive();
    rig.pipes = Pipes::default();
    drain(&mut reader);
    writer.write_all(b"late").unwrap();
    let (theirs, ours) = pipe().unwrap();
    let _kept = (theirs, ours.try_clone().unwrap());
    drop(rig.waiting.pipe(ours.into(), EventFlags::OUT).unwrap());
    assert!(!rig.is_ready());
}

#[test]
fn a_regular_file_is_written_without_a_wait() {
    let mut rig = Rig::new();
    let path = std::env::temp_dir().join(format!("ferrum-waiting-{}", std::process::id()));
    let file = File::create(&path).unwrap();
    let ours = rig.waiting.pipe(file.into(), EventFlags::OUT).unwrap();
    rig.pipes.write(ours, "hello".into(), rig.now);
    let written = std::fs::read(&path);
    std::fs::remove_file(&path).unwrap();
    assert_eq!(written.unwrap(), b"hello");
    assert!(!rig.is_ready());
}
