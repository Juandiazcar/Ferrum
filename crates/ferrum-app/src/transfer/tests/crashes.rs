//! A crash at every step of an import: the helper, the daemon and the window can stop anywhere,
//! and start again in any order. All of the import or none of it is there afterwards
//! (`FR-DATA-003`), also when another import is what comes next.

use std::time::Duration;

use ferrum_config::store::to_toml_string;
use ferrum_config::swap;
use ferrum_project::Project;
use ferrum_project::transfer::READY_DIR;

use super::*;

pub(super) const IMPORT: u64 = 5;
/// The steps of [`stop_at`].
pub(super) const STEPS: std::ops::RangeInclusive<u32> = 0..=8;
/// The step that commits the projects, and with them the import.
pub(super) const COMMITTED: u32 = 6;

/// The file name and text of a project over a directory of this computer.
pub(super) fn project(home: &Home, name: &str) -> (String, String) {
    let id = ferrum_project::ProjectId::new_random();
    let mut parts = Project::new(id, vec![home.work("front").into()]).unwrap().into_parts();
    parts.name = name.to_owned();
    let text = to_toml_string(&parts, &PROJECT_SCHEMA).unwrap();
    (id.file_name(), text)
}

fn rename(from: &Path, to: &Path) {
    fs::create_dir_all(to.parent().unwrap()).unwrap();
    fs::rename(from, to).unwrap();
}

/// Moves `entry` as `swap` does: the first half, or both.
fn move_entry(swap: &Swap, root: &Path, entry: &str, is_whole: bool) {
    swap.start(&[entry.to_owned()]).unwrap();
    if is_whole {
        swap.step(entry).unwrap();
    } else {
        rename(&root.join(entry), &swap.work_dir().join("old").join(entry));
    }
}

/// Import [`IMPORT`] of other settings (12 for 17) and projects (`new` for `old`), stopped after
/// `step`, as its files are then.
pub(super) fn stop_at(step: u32) -> Home {
    let mut home = Home::new("t-s");
    if step.is_multiple_of(2) {
        home.dirs.config = home.dirs.data.clone(); // as on macOS
    }
    home.write_config(SETTINGS_FILE, &settings_text(17.0));
    let (file, text) = project(&home, "old");
    let projects = home.dirs.data.join(PROJECTS_DIR);
    write(&projects.join(file), &text);
    let (file, text) = project(&home, "new");
    let staged = staging_dir(&home.dirs.data, IMPORT).join(READY_DIR).join(PROJECTS_DIR);
    write(&staged.join(&file), &text);

    let config = Swap::new(&home.dirs.config, "config", IMPORT);
    let data = Swap::new(&home.dirs.data, DATA_PART, IMPORT);
    write(&config.new_dir().join(SETTINGS_FILE), &settings_text(12.0)); // 0: prepared
    if (1..8).contains(&step) {
        move_entry(&config, &home.dirs.config, SETTINGS_FILE, step >= 2); // 1: half, 2: applied
    } else if step == 8 {
        move_entry(&config, &home.dirs.config, SETTINGS_FILE, true);
        rename(&config.work_dir().join("old"), &config.backup_dir()); // 8: committed
    }
    if step >= 3 {
        write(&data.new_dir().join(PROJECTS_DIR).join(&file), &text); // 3: prepared
    }
    if step >= 4 {
        move_entry(&data, &home.dirs.data, PROJECTS_DIR, step >= 5); // 4: half, 5: applied
    }
    if step >= COMMITTED {
        rename(&data.work_dir().join("old"), &data.backup_dir()); // 6: committed
    }
    if step >= 7 {
        data.commit().unwrap(); // 7: the daemon is done
    }
    home
}

pub(super) fn font_size(dir: &Path) -> f32 {
    settings_in(dir).appearance.font_size.get()
}

/// The names of the projects right in `dir`.
pub(super) fn names(dir: &Path) -> Vec<String> {
    let mut names = Vec::new();
    for file in contents::toml_files(dir).unwrap() {
        let text = fs::read_to_string(file).unwrap();
        names.push(parse::<ProjectParts>(&text, &PROJECT_SCHEMA).unwrap().0.name);
    }
    names
}

/// The settings in `config` and the projects in `data` are those of one side.
pub(super) fn assert_whole(config: &Path, data: &Path, step: u32) {
    let (size, name) = if step >= COMMITTED { (12.0, "new") } else { (17.0, "old") };
    assert_eq!(names(&data.join(PROJECTS_DIR)), [name], "step {step}");
    assert!((font_size(config) - size).abs() < f32::EPSILON, "step {step}: {}", font_size(config));
}

pub(super) fn assert_nothing_left(home: &Home, step: u32) {
    assert_eq!(Swap::pending(&home.dirs.config, "config").unwrap(), [], "step {step}");
    assert_eq!(Swap::pending(&home.dirs.data, DATA_PART).unwrap(), [], "step {step}");
    assert!(!staging_dir(&home.dirs.data, IMPORT).exists(), "step {step}");
}

pub(super) fn start_window(home: &Home) {
    assert!(recover(&home.dirs).is_some());
}

pub(super) fn start_daemon(home: &Home) {
    drop(home.daemon(Spawned::default()));
}

#[test]
fn an_import_cut_short_anywhere_is_whole_after_the_window_and_the_daemon_start() {
    for step in STEPS {
        let home = stop_at(step);
        start_window(&home);
        start_daemon(&home);
        assert_whole(&home.dirs.config, &home.dirs.data, step);
        assert_nothing_left(&home, step);
        start_daemon(&home);
        start_window(&home);
        assert_whole(&home.dirs.config, &home.dirs.data, step);
    }
}

#[test]
fn an_import_cut_short_anywhere_is_whole_after_the_daemon_and_the_window_start() {
    for step in STEPS {
        let home = stop_at(step);
        start_daemon(&home);
        start_window(&home);
        assert_whole(&home.dirs.config, &home.dirs.data, step);
        assert_nothing_left(&home, step);
        start_window(&home);
        start_daemon(&home);
        assert_whole(&home.dirs.config, &home.dirs.data, step);
    }
}

/// A second import of the settings, before anything started again: its backup has the whole of
/// one side too, and no later start undoes it.
#[test]
fn a_second_import_after_one_cut_short_anywhere_stays() {
    for step in STEPS {
        let home = stop_at(step);
        let path = home.root.join("second.ferrum");
        fs::write(&path, packed(&[("config/settings.toml", &settings_text(19.0))])).unwrap();
        let _preview = home.opened(6, &path);
        let outcome = home.import(6, ImportMode::Replace, &[]);
        assert!(matches!(outcome, TransferOutcome::Imported { .. }), "step {step}: {outcome:?}");
        start_daemon(&home);
        start_window(&home);
        assert!((font_size(&home.dirs.config) - 19.0).abs() < f32::EPSILON, "step {step}");
        let backup = Swap::new(&home.dirs.config, "config", 6).backup_dir();
        assert_whole(&backup, &home.dirs.data, step);
        assert_nothing_left(&home, step);
    }
}

/// The same with projects, given to a daemon that started again.
#[test]
fn a_second_import_with_projects_after_one_cut_short_anywhere_stays() {
    for step in STEPS {
        let home = stop_at(step);
        let (file, text) = project(&home, "third");
        let entry = format!("data/{PROJECTS_DIR}/{file}");
        let path = home.root.join("second.ferrum");
        let files = [("config/settings.toml", settings_text(19.0)), (entry.as_str(), text)];
        fs::write(&path, packed(&files.each_ref().map(|(name, text)| (*name, text.as_str()))))
            .unwrap();
        let daemon = home.start();
        let _preview = home.opened(6, &path);
        let outcome = home.import(6, ImportMode::Replace, &[]);
        assert!(matches!(outcome, TransferOutcome::Imported { .. }), "step {step}: {outcome:?}");
        daemon.stop();
        start_window(&home);
        assert!((font_size(&home.dirs.config) - 19.0).abs() < f32::EPSILON, "step {step}");
        assert_eq!(names(&home.dirs.data.join(PROJECTS_DIR)), ["third"], "step {step}");
        let backup = |root, part| Swap::new(root, part, 6).backup_dir();
        let config = backup(&home.dirs.config, "config");
        assert_whole(&config, &backup(&home.dirs.data, DATA_PART), step);
        assert_nothing_left(&home, step);
    }
}

/// Tells once that something was logged.
struct Told(std::sync::mpsc::Sender<()>);

impl io::Write for Told {
    fn write(&mut self, line: &[u8]) -> io::Result<usize> {
        if String::from_utf8_lossy(line).contains(recovery::WAITING) {
            self.0.send(()).unwrap();
        }
        Ok(line.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

/// A daemon that outlived the window is still at the import: its end is waited for, and followed.
#[test]
fn the_recovery_waits_for_a_daemon_that_is_importing() {
    let home = stop_at(5);
    let data = Swap::new(&home.dirs.data, DATA_PART, IMPORT);
    let lock = swap::lock(&home.dirs.data, DATA_PART, Duration::ZERO).unwrap().unwrap();
    let (told, waiting) = std::sync::mpsc::channel();
    let committing = std::thread::spawn(move || {
        waiting.recv().unwrap(); // the recovery found the lock taken
        data.commit().unwrap();
        drop(lock);
    });
    let log = tracing_subscriber::fmt().with_writer(move || Told(told.clone())).finish();
    tracing::subscriber::with_default(log, || start_window(&home));
    committing.join().unwrap();
    assert_whole(&home.dirs.config, &home.dirs.data, COMMITTED);
    assert_nothing_left(&home, 5);
}

/// One that does not end is left alone, with the files it reads: nothing is undone under it, and
/// no other import starts.
#[test]
fn a_daemon_that_goes_on_importing_is_left_alone() {
    let home = stop_at(5);
    let lock = swap::lock(&home.dirs.data, DATA_PART, Duration::ZERO).unwrap().unwrap();
    let path = home.root.join("second.ferrum");
    fs::write(&path, packed(&[("config/settings.toml", &settings_text(19.0))])).unwrap();
    let _preview = home.opened(6, &path);
    assert_eq!(failed(&home.import(6, ImportMode::Merge, &[])), TransferFailure::Busy);
    start_window(&home); // alone, so every staging directory looks like a leftover
    assert!((font_size(&home.dirs.config) - 12.0).abs() < f32::EPSILON, "as it was");
    assert!(staging_dir(&home.dirs.data, IMPORT).join(READY_DIR).exists());
    drop(lock);
    start_window(&home);
    start_daemon(&home);
    assert_whole(&home.dirs.config, &home.dirs.data, 5);
}

/// `docs/10` §4: staged history and half archives do not outlive their dialog by a start, and
/// those of an open window are not touched.
#[test]
fn a_start_removes_the_leftovers_of_transfers_that_nobody_has_open() {
    let home = Home::new("t-w");
    let staging = staging_dir(&home.dirs.data, 7);
    let partial = recovery::partial(&home.root.join("all.ferrum"), 7);
    write(&staging.join(HISTORY_DIR).join("1.txt"), "a secret");
    write(&partial, "half");
    recovery::note_partial(&staging, &partial).unwrap();
    // A note that names something else is not followed.
    let (forged, victim) = (staging_dir(&home.dirs.data, 8), home.root.join("mine.txt"));
    write(&victim, "mine");
    fs::create_dir_all(&forged).unwrap();
    recovery::note_partial(&forged, &victim).unwrap();

    let window = recovery::join(&home.dirs.data).unwrap().unwrap();
    let second = recover(&home.dirs).unwrap();
    assert!(staging.exists() && partial.exists(), "another window is open");
    drop((window, second));
    let _present = recover(&home.dirs).unwrap();
    assert!(!staging.exists() && !partial.exists() && !forged.exists());
    assert!(victim.exists());
}

/// Another process keeps the lock of the windows for itself: neither a start nor a transfer
/// hangs, and nothing is taken for a leftover.
#[test]
fn a_lock_that_another_process_keeps_hangs_nothing() {
    let home = Home::new("t-l");
    home.write_settings(17.0);
    let staging = staging_dir(&home.dirs.data, 7);
    fs::create_dir_all(&staging).unwrap();
    let path = home.dirs.data.join(".transfer.lock");
    let foreign = swap::lock_file(&path).unwrap();
    foreign.lock().unwrap();
    let (done, ended) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let is_present = recover(&home.dirs).is_some();
        let archive = home.export(&[Part::Settings]);
        done.send((is_present, staging.exists(), archive.exists())).unwrap();
    });
    let outcome = ended.recv_timeout(Duration::from_secs(60));
    drop(foreign);
    assert_eq!(outcome, Ok((false, true, true)), "it goes on without the lock");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        let home = Home::new("t-l");
        let _present = recover(&home.dirs).unwrap();
        let lock = fs::metadata(home.dirs.data.join(".transfer.lock")).unwrap();
        assert_eq!(lock.permissions().mode() & 0o777, 0o600);
    }
}
