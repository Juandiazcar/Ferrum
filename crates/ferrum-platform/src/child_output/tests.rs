//! A child writing far more than a pipe buffer holds is read to the end while it runs, so it
//! never blocks and exits.

use std::io::{self, Write as _};

use super::*;

/// Bytes the writer child prints: many times any pipe buffer (4 KiB on Windows, 64 KiB on Unix).
const LARGE: usize = 512 * 1_024;
/// The variable that makes the `writer` test the writer child.
const WRITER: &str = "FERRUM_TEST_CHILD_OUTPUT_WRITER";

/// The child: prints [`LARGE`] bytes of `x`; ignored when run directly.
#[test]
#[ignore = "the child of the child-output test"]
fn writer() {
    if std::env::var_os(WRITER).is_some() {
        let mut out = io::stdout().lock();
        out.write_all(&vec![b'x'; LARGE]).unwrap();
        out.flush().unwrap();
    }
}

#[test]
fn a_large_output_is_read_while_the_child_runs() {
    let mut command = Command::new(std::env::current_exe().unwrap());
    command.args(["child_output::tests::writer", "--exact", "--ignored", "--nocapture"]);
    command.env(WRITER, "1").stdin(Stdio::null()).stderr(Stdio::null());
    let (mut child, mut output) = ChildOutput::spawn(command).unwrap();
    let mut read = Vec::new();
    while output.drain(&mut read).unwrap() == Drained::More {
        wait(output.watch()).unwrap();
    }
    assert!(child.wait().unwrap().success());
    let xs: usize = read.split(|&byte| byte != b'x').map(<[u8]>::len).sum();
    assert!(xs >= LARGE, "{xs} of {LARGE} bytes");
}

#[test]
fn a_child_output_can_move_to_another_thread() {
    fn sendable<T: Send>() {}
    sendable::<ChildOutput>();
}
