//! `autostart::terminate_daemon` against a real child. In its own test binary: a child forked
//! while another test of the same process holds a lock or a pipe would inherit them until it
//! execs, which makes those tests flaky.

#![allow(clippy::unwrap_used, reason = "test code: a failed expectation is a failed test")]

use std::process::{Child, Command, Stdio};

use ferrum_platform::autostart::terminate_daemon;

/// A child that waits on its standard input until it is stopped.
fn waiting_child() -> Child {
    #[cfg(unix)]
    let mut command = Command::new("cat");
    #[cfg(windows)]
    let mut command = {
        let mut command = Command::new("cmd");
        let _same = command.args(["/c", "pause"]);
        command
    };
    command.stdin(Stdio::piped()).stdout(Stdio::null()).spawn().unwrap()
}

#[test]
fn a_started_process_can_be_stopped() {
    let mut child = waiting_child();
    terminate_daemon(child.id()).unwrap();
    let status = child.wait().unwrap();
    assert!(!status.success(), "stopped, not finished: {status:?}");
    assert!(terminate_daemon(u32::MAX).is_err(), "no such process");
}
