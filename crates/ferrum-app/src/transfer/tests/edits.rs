//! What the user changes between an import cut short and its end: no order of starts loses it,
//! also when the first try to undo the import fails.

use super::crashes::{
    COMMITTED, STEPS, assert_nothing_left, font_size, names, project, start_daemon, start_window,
    stop_at,
};
use super::*;

/// The size the user sets in between.
const EDITED: f32 = 23.0;

/// Whether a file that is not in a hidden directory has `text`: the user can find it.
fn is_found(home: &Home, text: &str) -> bool {
    home.everything().iter().any(|(path, bytes)| {
        let below = path.strip_prefix(home.root.path()).unwrap();
        let is_hidden = |part: &std::ffi::OsStr| part.to_string_lossy().starts_with('.');
        bytes == text.as_bytes() && !below.iter().any(is_hidden)
    })
}

/// Settings and a project as the user leaves them while an import is half done.
fn edit(home: &Home) -> String {
    home.write_config(SETTINGS_FILE, &settings_text(EDITED));
    let (file, text) = project(home, "made");
    write(&home.dirs.data.join(PROJECTS_DIR).join(file), &text);
    text
}

fn assert_nothing_lost(home: &Home, step: u32, made: &str) {
    assert_nothing_left(home, step);
    let is_committed = step >= COMMITTED;
    // What had not moved yet was edited in its place, and stays.
    let size = if is_committed || step == 0 { EDITED } else { 17.0 };
    let size_here = font_size(&home.dirs.config);
    assert!((size_here - size).abs() < f32::EPSILON, "step {step}: {size_here}");
    let expected: &[&str] = match step {
        COMMITTED.. => &["made", "new"],
        4.. => &["old"],
        _ => &["made", "old"],
    };
    let mut here = names(&home.dirs.data.join(PROJECTS_DIR));
    here.sort();
    assert_eq!(here, expected, "step {step}");
    assert!(is_found(home, made), "step {step}: the project made in between");
    assert!(is_found(home, &settings_text(EDITED)), "step {step}: the edited settings");
    assert!(step == 0 || is_found(home, &settings_text(17.0)), "step {step}: the old settings");
}

type Start = fn(&Home);

const ORDERS: [[Start; 2]; 2] = [[start_window, start_daemon], [start_daemon, start_window]];

#[test]
fn a_change_between_a_crash_and_the_recovery_is_kept() {
    for step in STEPS {
        for order in ORDERS {
            let home = stop_at(step);
            let made = edit(&home);
            for start in order {
                start(&home);
            }
            assert_nothing_lost(&home, step, &made);
            for start in order {
                start(&home);
            }
            assert_nothing_lost(&home, step, &made);
        }
    }
}

/// Directories that cannot be written for the first starts, as a disk that stays full.
#[cfg(unix)]
#[test]
fn a_change_after_an_undo_that_failed_is_kept() {
    use std::os::unix::fs::PermissionsExt as _;
    for step in STEPS {
        for order in ORDERS {
            let home = stop_at(step);
            let set_mode = |mode| {
                for dir in [&home.dirs.config, &home.dirs.data] {
                    fs::set_permissions(dir, fs::Permissions::from_mode(mode)).unwrap();
                }
            };
            start_locks(&home);
            set_mode(0o500);
            let before = home.everything();
            let _none = recover(&home.dirs);
            drop(home.daemon(Spawned::default()));
            let after = home.everything();
            set_mode(0o700);
            let is_moved = (1..COMMITTED).contains(&step);
            assert!(!is_moved || !Swap::pending(&home.dirs.config, "config").unwrap().is_empty());
            assert!(
                before.keys().all(|path| after.contains_key(path)
                    || path
                        .components()
                        .any(|part| { part.as_os_str().to_string_lossy().starts_with('.') })),
                "step {step}: nothing visible went"
            );
            let made = edit(&home);
            for start in order {
                start(&home);
            }
            assert_nothing_lost(&home, step, &made);
        }
    }
}

/// The lock files, so that the starts get as far as the moves.
#[cfg(unix)]
fn start_locks(home: &Home) {
    for (dir, name) in [
        (&home.dirs.config, ".import-config.lock"),
        (&home.dirs.data, ".import-data.lock"),
        (&home.dirs.data, ".transfer.lock"),
    ] {
        drop(ferrum_config::swap::lock_file(&dir.join(name)).unwrap());
    }
}
