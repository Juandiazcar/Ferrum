//! The working directory of the program in the foreground of a real terminal (`docs/11` §2).

#![cfg(target_os = "linux")]
#![allow(clippy::unwrap_used, reason = "test code: a failed expectation is a failed test")]

use std::path::Path;
use std::time::{Duration, Instant};

use ferrum_pty::{PtyChild, PtySize, SpawnSpec};
use ferrum_testkit::temp::TempDir;

/// Time the program may take to start.
const DEADLINE: Duration = Duration::from_secs(10);

/// A program that sleeps in `cwd`.
fn sleep_in(cwd: &Path) -> SpawnSpec {
    SpawnSpec {
        program: "/bin/sleep".into(),
        args: vec!["60".into()],
        cwd: cwd.to_path_buf(),
        env: Vec::new(),
        size: PtySize { cols: 80.try_into().unwrap(), rows: 24.try_into().unwrap(), cell: (0, 0) },
    }
}

/// Waits until the program of `child` is the foreground one, in `cwd`.
fn wait_for(child: &dyn PtyChild, cwd: &Path) {
    let begun = Instant::now();
    while child.foreground_cwd().as_deref() != Some(cwd) {
        assert!(begun.elapsed() < DEADLINE, "{:?}", child.foreground_cwd());
        std::thread::sleep(Duration::from_millis(5));
    }
}

#[test]
fn it_is_the_directory_of_the_program_until_it_is_deleted() {
    let dir = TempDir::new("foreground-cwd").unwrap();
    let inner = dir.path().canonicalize().unwrap().join("a b");
    std::fs::create_dir(&inner).unwrap();
    let session = ferrum_pty::native_backend().spawn(&sleep_in(&inner)).unwrap();
    wait_for(&*session.child, &inner);
    std::fs::remove_dir(&inner).unwrap();
    assert_eq!(session.child.foreground_cwd(), None);
    session.child.close().unwrap();
}

/// The file system is not asked about the directory: on a dead network mount that would hold the
/// daemon's I/O thread. Seen here as a directory whose parent may not be entered.
#[test]
fn its_directory_is_not_looked_at() {
    use std::os::unix::fs::PermissionsExt as _;
    let dir = TempDir::new("foreground-cwd-closed").unwrap();
    let outer = dir.path().canonicalize().unwrap().join("outer");
    let inner = outer.join("inner");
    std::fs::create_dir_all(&inner).unwrap();
    let session = ferrum_pty::native_backend().spawn(&sleep_in(&inner)).unwrap();
    wait_for(&*session.child, &inner);
    let allow = |mode| {
        std::fs::set_permissions(&outer, std::fs::Permissions::from_mode(mode)).unwrap();
    };
    allow(0o000);
    let can_enter = inner.is_dir(); // root enters anything: nothing to see then
    let cwd = session.child.foreground_cwd();
    allow(0o700);
    session.child.close().unwrap();
    assert!(can_enter || cwd.as_ref() == Some(&inner), "{cwd:?}");
}
