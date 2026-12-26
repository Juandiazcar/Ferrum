use std::cell::Cell;

use ferrum_testkit::temp::TempDir;

use super::*;

/// Which operations on the disk fail.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Fault {
    Once,
    /// A disk that stays full: the undo fails too.
    FromThenOn,
}

thread_local! {
    /// How many operations still work, and what fails then.
    static FAULT: Cell<Option<(u32, Fault)>> = const { Cell::new(None) };
}

/// Called before every rename, write and sync.
pub(super) fn fail_if_told() -> io::Result<()> {
    let (left, next) = match FAULT.get() {
        None => return Ok(()),
        Some((0, Fault::Once)) => (0, None),
        Some((0, Fault::FromThenOn)) => (0, Some((0, Fault::FromThenOn))),
        Some((left, fault)) => (left, Some((left - 1, fault))),
    };
    FAULT.set(next);
    if left == 0 { Err(io::ErrorKind::StorageFull.into()) } else { Ok(()) }
}

/// A root with `a` and `dir/b`, and a swap that replaces both and adds `c`.
fn prepared(label: &str) -> (TempDir, Swap, Vec<String>) {
    let root = TempDir::new(label).unwrap();
    fs::write(root.join("a"), "old a").unwrap();
    fs::create_dir(root.join("dir")).unwrap();
    fs::write(root.join("dir").join("b"), "old b").unwrap();
    let swap = Swap::new(root.path(), "data", 7);
    fs::create_dir_all(swap.new_dir().join("dir")).unwrap();
    for (name, text) in [("a", "new a"), ("dir/b", "new b"), ("c", "new c")] {
        fs::write(swap.new_dir().join(name), text).unwrap();
    }
    (root, swap, ["a", "dir", "c"].map(String::from).to_vec())
}

fn read(root: &TempDir, name: &str) -> Option<String> {
    fs::read_to_string(root.join(name)).ok()
}

fn assert_untouched(root: &TempDir, swap: &Swap) {
    assert_eq!(read(root, "a").as_deref(), Some("old a"));
    assert_eq!(read(root, "dir/b").as_deref(), Some("old b"));
    assert_eq!(read(root, "c"), None);
    assert!(!exists(&swap.work_dir()) && !swap.is_committed());
}

#[test]
#[cfg_attr(miri, ignore = "Miri cannot sync a directory (fsync)")]
fn a_commit_replaces_everything_and_keeps_a_backup() {
    let (root, swap, entries) = prepared("swap-commit");
    swap.apply(&entries).unwrap();
    swap.commit().unwrap();
    for (name, text) in [("a", "new a"), ("dir/b", "new b"), ("c", "new c")] {
        assert_eq!(read(&root, name).as_deref(), Some(text));
    }
    assert_eq!(fs::read_to_string(swap.backup_dir().join("dir/b")).unwrap(), "old b");
    assert!(!exists(&swap.work_dir()));
    assert_eq!(Swap::pending(root.path(), "data").unwrap(), []);
    assert!(swap.apply(&entries).is_err(), "a number is used once: its backup is kept");
    assert_eq!(fs::read_to_string(swap.backup_dir().join("a")).unwrap(), "old a");
}

#[test]
#[cfg_attr(miri, ignore = "Miri cannot sync a directory (fsync)")]
fn a_failure_in_the_middle_moves_everything_back() {
    let (root, swap, mut entries) = prepared("swap-fail");
    entries.push("missing".into());
    assert!(swap.apply(&entries).is_err());
    assert_untouched(&root, &swap);
}

/// A crash after any number of moves, also half-way through one, is undone at the next start.
#[test]
#[cfg_attr(miri, ignore = "Miri cannot sync a directory (fsync)")]
fn a_crash_at_any_point_before_the_commit_is_undone() {
    for steps in 0..=3 {
        for half in [false, true] {
            let (root, swap, entries) = prepared("swap-crash");
            swap.start(&entries).unwrap();
            entries.iter().take(steps).for_each(|entry| swap.step(entry).unwrap());
            if let Some(entry) = entries.get(steps).filter(|_| half) {
                let (live, _, old) = swap.places(entry);
                if exists(&live) {
                    rename_into(&live, &old).unwrap();
                }
            }
            let pending = Swap::pending(root.path(), "data").unwrap();
            assert_eq!(pending, std::slice::from_ref(&swap));
            for swap in &pending {
                swap.roll_back().unwrap();
            }
            assert_untouched(&root, &swap);
        }
    }
}

/// A crash while a finished roll back removes its files must not undo it.
#[test]
#[cfg_attr(miri, ignore = "Miri cannot sync a directory (fsync)")]
fn a_crash_in_the_clean_up_changes_nothing() {
    let (root, swap, entries) = prepared("swap-clean");
    fs::remove_dir_all(swap.new_dir().join("dir")).unwrap(); // half removed, the plan first
    fs::remove_file(swap.new_dir().join("a")).unwrap();
    assert!(!exists(&swap.plan_file()));
    swap.roll_back().unwrap();
    assert_untouched(&root, &swap);
    let (root, swap, _) = prepared("swap-discard");
    swap.start(&entries).unwrap();
    swap.step("a").unwrap();
    swap.discard().unwrap();
    assert!(exists(&swap.work_dir()), "a started swap is only undone");
    swap.roll_back().unwrap();
    assert_untouched(&root, &swap);
}

#[test]
#[cfg_attr(miri, ignore = "Miri cannot sync a directory (fsync)")]
fn a_crash_after_the_commit_keeps_the_new_files() {
    let (root, swap, entries) = prepared("swap-late");
    swap.apply(&entries).unwrap();
    fs::rename(swap.old_dir(), swap.backup_dir()).unwrap(); // the crash: no clean-up
    swap.roll_back().unwrap();
    assert_eq!(read(&root, "a").as_deref(), Some("new a"));
    assert!(!exists(&swap.work_dir()));
}

#[test]
fn an_entry_outside_the_root_is_refused() {
    let (root, swap, _) = prepared("swap-outside");
    for entry in ["../a", "/etc/hosts", "", "a\nb"] {
        assert!(swap.apply(&[entry.to_owned()]).is_err(), "{entry:?}");
    }
    assert_untouched(&root, &swap);
    assert_eq!(Swap::pending(&root.join("none"), "data").unwrap(), []);
}

/// The commit's rename is done, the rest of it is not: the old files are the backup, so
/// whoever ends the swap keeps the new ones.
#[test]
#[cfg_attr(miri, ignore = "Miri cannot sync a directory (fsync)")]
fn a_roll_back_after_the_commits_rename_keeps_the_new_files() {
    let (root, swap, entries) = prepared("swap-renamed");
    swap.apply(&entries).unwrap();
    fs::rename(swap.old_dir(), swap.backup_dir()).unwrap();
    swap.roll_back().unwrap();
    for (name, text) in [("a", "new a"), ("dir/b", "new b"), ("c", "new c")] {
        assert_eq!(read(&root, name).as_deref(), Some(text));
    }
    assert!(!exists(&swap.work_dir()));
}

/// A root that cannot be read takes the rename but not the sync after it.
#[cfg(unix)]
#[test]
#[cfg_attr(miri, ignore = "Miri cannot sync a directory (fsync)")]
fn a_commit_that_cannot_be_synced_is_still_one() {
    use std::os::unix::fs::PermissionsExt as _;
    let (root, swap, entries) = prepared("swap-unsynced");
    swap.apply(&entries).unwrap();
    let mode = |mode| fs::set_permissions(root.path(), fs::Permissions::from_mode(mode));
    mode(0o300).unwrap();
    let committed = swap.commit();
    mode(0o700).unwrap();
    committed.unwrap();
    assert!(swap.is_committed());
    assert_eq!(read(&root, "a").as_deref(), Some("new a"));
    for swap in Swap::pending(root.path(), "data").unwrap() {
        swap.roll_back().unwrap(); // the next start
    }
    assert_eq!(read(&root, "a").as_deref(), Some("new a"));
    assert!(!exists(&swap.work_dir()));
}

#[test]
fn one_process_at_a_time_has_the_lock_of_a_part() {
    let root = TempDir::new("swap-lock").unwrap();
    let none = Duration::ZERO;
    let held = lock(root.path(), "data", none).unwrap().unwrap();
    assert!(lock(root.path(), "data", none).unwrap().is_none());
    assert!(lock(root.path(), "config", none).unwrap().is_some());
    let waiting = std::thread::scope(|scope| {
        let waiter = scope.spawn(|| lock(root.path(), "data", Duration::from_secs(30)));
        drop(held);
        waiter.join().unwrap()
    });
    assert!(waiting.unwrap().is_some());
    assert_eq!(Swap::pending(root.path(), "data").unwrap(), [], "the lock is no swap");
}

/// A child that is being started has every file of its parent until its program runs, so a lock
/// that ends with the file was still held for a moment after it was given back.
#[test]
fn a_copy_of_the_file_does_not_keep_the_lock() {
    let root = TempDir::new("swap-copy").unwrap();
    let held = lock(root.path(), "data", Duration::ZERO).unwrap().unwrap();
    let _of_a_child = held.0.try_clone().unwrap();
    drop(held);
    assert!(lock(root.path(), "data", Duration::ZERO).unwrap().is_some());
}

/// Every text below `root`, wherever it is.
fn texts(root: &Path) -> Vec<String> {
    let mut found = Vec::new();
    let mut left = vec![root.to_path_buf()];
    while let Some(path) = left.pop() {
        if path.is_dir() {
            left.extend(fs::read_dir(path).unwrap().map(|entry| entry.unwrap().path()));
        } else {
            found.push(fs::read_to_string(path).unwrap());
        }
    }
    found
}

/// Whichever operation fails, once or from then on: either all is as it was, or the swap says
/// that it is not, and what the user changes or makes until it is undone is not lost.
#[test]
#[cfg_attr(miri, ignore = "Miri cannot sync a directory (fsync)")]
fn a_failure_at_any_operation_is_undone_or_told_and_loses_nothing() {
    let mut told = 0;
    for fault in [Fault::Once, Fault::FromThenOn] {
        for operation in 0.. {
            let (root, swap, entries) = prepared("swap-fault");
            FAULT.set(Some((operation, fault)));
            let applied = swap.apply(&entries);
            FAULT.set(None);
            if applied.is_ok() {
                break; // it has fewer operations
            }
            if !swap.is_started() {
                swap.roll_back().unwrap(); // what is left, if any, is no move
                assert_untouched(&root, &swap);
                continue;
            }
            told += 1;
            // What did not move yet is edited in its place, as any file, and stays there.
            let after = |entry: &str, name: &str| {
                let is_away = exists(&swap.places(entry).2);
                if is_away { format!("old {name}") } else { format!("mine {name}") }
            };
            let expected = [after("a", "a"), after("dir", "b")];
            for (dir, name) in [("", "a"), ("dir", "b"), ("dir", "made")] {
                fs::create_dir_all(root.join(dir)).unwrap();
                fs::write(root.join(dir).join(name), format!("mine {name}")).unwrap();
            }
            swap.roll_back().unwrap();
            let here = ["a", "dir/b"].map(|name| read(&root, name).unwrap());
            assert_eq!(here, expected, "{fault:?} {operation}");
            let texts = texts(root.path());
            for mine in ["mine a", "mine b", "mine made"] {
                assert!(texts.iter().any(|text| text == mine), "{fault:?} {operation}: {mine}");
            }
            assert!(!exists(&swap.work_dir()));
        }
    }
    assert!(told > 0, "no undo failed");
}

/// An undo that is itself cut short at any operation goes on where it was, a file that the user
/// changed and one the user deleted included.
#[test]
#[cfg_attr(miri, ignore = "Miri cannot sync a directory (fsync)")]
fn an_undo_cut_short_anywhere_is_ended_by_the_next_one() {
    for operation in 0.. {
        let (root, swap, entries) = prepared("swap-undo");
        swap.start(&entries).unwrap();
        entries.iter().try_for_each(|entry| swap.step(entry)).unwrap();
        fs::remove_file(root.join("a")).unwrap();
        fs::write(root.join("dir").join("b"), "mine").unwrap();
        FAULT.set(Some((operation, Fault::Once)));
        let undone = swap.roll_back();
        if undone.is_ok() && FAULT.take().is_some() {
            break;
        }
        swap.roll_back().unwrap();
        assert_untouched(&root, &swap);
        let kept = fs::read_to_string(swap.changed_dir().join("dir/b"));
        assert_eq!(kept.unwrap(), "mine", "{operation}");
        assert_eq!(texts(root.path()).len(), 3, "{operation}: the two old files and the kept one");
    }
}

/// Undone, a file as it was put in place goes; one written since is the user's, whatever its
/// length, and a second one does not replace the first.
#[test]
#[cfg_attr(miri, ignore = "Miri cannot sync a directory (fsync)")]
fn an_undo_keeps_what_was_changed_and_nothing_else() {
    let (root, swap, entries) = prepared("swap-same");
    swap.apply(&entries).unwrap();
    swap.roll_back().unwrap();
    assert!(!exists(&swap.changed_dir()), "nothing was changed");
    assert_untouched(&root, &swap);
    for (round, place) in [(1, "changed-7-data"), (2, "changed-7-data.2")] {
        fs::create_dir_all(swap.new_dir()).unwrap();
        fs::write(swap.new_dir().join("a"), "new a").unwrap();
        swap.apply(&["a".to_owned()]).unwrap();
        fs::write(root.join("a"), format!("mine{round}")).unwrap(); // as long as the new one
        swap.roll_back().unwrap();
        assert_untouched(&root, &swap);
        assert_eq!(read(&root, &format!("{place}/a")).unwrap(), format!("mine{round}"));
    }
}

#[cfg(unix)]
#[test]
fn the_lock_file_is_the_owners_only() {
    use std::os::unix::fs::PermissionsExt as _;
    let root = TempDir::new("swap-mode").unwrap();
    let _held = lock(root.path(), "data", Duration::ZERO).unwrap().unwrap();
    let mode = fs::metadata(root.join(".import-data.lock")).unwrap().permissions().mode();
    assert_eq!(mode & 0o777, 0o600);
}
