//! A child writing far more than a pipe buffer holds is read to the end while it runs, so it
//! never blocks and exits.

use std::io::{self, Write as _};

use super::*;

/// Bytes the writer child prints: many times any pipe buffer (4 KiB on Windows, 64 KiB on Unix).
const LARGE: usize = 512 * 1_024;
/// The variable that makes the `writer` test the writer child: how many bytes it prints.
const WRITER: &str = "FERRUM_TEST_CHILD_OUTPUT_WRITER";

/// The child: prints the bytes it is told of `x`; ignored when run directly.
#[test]
#[ignore = "the child of the child-output test"]
fn writer() {
    if let Some(bytes) = std::env::var(WRITER).ok().and_then(|bytes| bytes.parse().ok()) {
        let mut out = io::stdout().lock();
        // The parent stops reading an output that is too long, and the pipe breaks.
        let _written = out.write_all(&vec![b'x'; bytes]).and_then(|()| out.flush());
    }
}

/// A child that prints `bytes` bytes of `x`.
fn writing(bytes: usize) -> (Child, ChildOutput) {
    let mut command = Command::new(std::env::current_exe().unwrap());
    command.args(["child_output::tests::writer", "--exact", "--ignored", "--nocapture"]);
    command.env(WRITER, bytes.to_string()).stdin(Stdio::null()).stderr(Stdio::null());
    ChildOutput::spawn(command).unwrap()
}

#[test]
fn a_large_output_is_read_while_the_child_runs() {
    let (mut child, mut output) = writing(LARGE);
    let mut read = Vec::new();
    while output.drain(&mut read).unwrap() == Drained::More {
        wait(output.watch()).unwrap();
    }
    assert!(child.wait().unwrap().success());
    let xs: usize = read.split(|&byte| byte != b'x').map(<[u8]>::len).sum();
    assert!(xs >= LARGE, "{xs} of {LARGE} bytes");
}

/// What it wrote is kept in memory, so it cannot be endless.
#[test]
fn an_output_that_is_too_long_is_refused() {
    let (mut child, mut output) = writing(2 * MAX_OUTPUT_BYTES);
    let mut read = Vec::new();
    let refused = loop {
        match output.drain(&mut read) {
            Ok(Drained::More) => wait(output.watch()).unwrap(),
            Ok(Drained::Ended) => panic!("{} bytes were taken", read.len()),
            Err(error) => break error,
        }
    };
    assert_eq!(refused.kind(), io::ErrorKind::FileTooLarge);
    assert!(read.len() <= MAX_OUTPUT_BYTES);
    drop(output);
    child.wait().unwrap();
}

#[test]
fn a_child_output_can_move_to_another_thread() {
    fn sendable<T: Send>() {}
    sendable::<ChildOutput>();
}
