//! Transfers that do not happen, or stop half-way: nothing of the user's may change then.

use ferrum_project::transfer::STAGING_PREFIX;

use super::*;

#[test]
fn an_archive_that_is_not_usable_changes_nothing() {
    let a = Home::new("t-3");
    a.write_settings(17.0);
    a.write_config("themes/mine.toml", THEME);
    let good = fs::read(a.export(&[Part::Settings, Part::Themes])).unwrap();
    let b = Home::new("t-4");
    b.write_settings(21.0);
    let before = b.everything();
    let project = "schema_version = 1\nid = \"00000000-0000-0000-0000-000000000001\"\n\
        name = \"p\"\nroots = []\n";
    let cases = [
        ("truncated", good[..good.len() / 2].to_vec(), TransferFailure::BadArchive),
        ("not an archive", b"hello".to_vec(), TransferFailure::BadArchive),
        ("empty", Vec::new(), TransferFailure::BadArchive),
        ("nothing of ours", packed(&[("config/evil.sh", "x")]), TransferFailure::BadArchive),
        ("broken theme", packed(&[("config/themes/x.toml", "x")]), TransferFailure::BadArchive),
        ("no directory", packed(&[("data/projects/p.toml", project)]), TransferFailure::BadArchive),
        (
            "newer settings",
            packed(&[("config/settings.toml", "schema_version = 999")]),
            TransferFailure::TooNew,
        ),
    ];
    for (what, bytes, failure) in cases {
        let path = b.root.join("bad.ferrum");
        fs::write(&path, bytes).unwrap();
        assert_eq!(failed(&b.open(5, &path)), failure, "{what}");
        assert_eq!(b.everything(), before, "{what}");
    }
    assert_eq!(failed(&b.open(5, &b.root.join("none"))), TransferFailure::Unreadable);
    assert_eq!(failed(&b.open(5, b.root.path())), TransferFailure::Unreadable, "a directory");
    assert_eq!(failed(&b.import(5, ImportMode::Merge, &[])), TransferFailure::Failed, "not open");
}

/// Directories that cannot be used are asked for again; the archive stays open for that.
#[test]
fn directories_that_cannot_be_used_change_nothing() {
    let a = Home::new("t-r");
    let mut daemon = a.start();
    let (front, back) = (a.work("front"), a.work("back"));
    daemon.project("shop", &[front.clone(), back.clone()]);
    let archive = a.export(&ALL);
    let before = a.everything();
    let _preview = a.opened(5, &archive);
    for roots in [
        moves(&[(&front, "relative")]),
        moves(&[(&front, "")]),
        moves(&[(&front, &back)]), // two roots of one project in one place
    ] {
        let outcome = a.import(5, ImportMode::Replace, &roots);
        assert_eq!(failed(&outcome), TransferFailure::BadRoots, "{roots:?}");
        assert!(staging_dir(&a.dirs.data, 5).is_dir());
    }
    assert_eq!(a.do_job(&TransferJob::Discard { id: 5, path: None }), TransferOutcome::Discarded);
    assert_eq!(a.everything(), before);
    daemon.stop();
}

/// The daemon cannot write its files: the settings, already swapped, go back.
#[test]
fn a_failure_in_the_middle_undoes_the_settings_too() {
    let home = Home::new("t-m");
    home.write_settings(17.0);
    let mut daemon = home.start();
    daemon.project("shop", &[home.work("front")]);
    let archive = home.export(&ALL);
    home.write_settings(21.0);
    let _preview = home.opened(5, &archive);
    // A file where the daemon's working directory goes: as good as a full disk.
    let blocked = Swap::new(&home.dirs.data, DATA_PART, 5).work_dir();
    fs::write(&blocked, "").unwrap();
    let outcome = home.import(5, ImportMode::Replace, &[]);
    assert_eq!(failed(&outcome), TransferFailure::Failed);
    fs::remove_file(&blocked).unwrap();
    assert!((home.settings().appearance.font_size.get() - 21.0).abs() < f32::EPSILON);
    assert_eq!(home.projects().len(), 1);
    let left = home.everything();
    let is_left = |path: &Path| {
        let path = path.to_string_lossy();
        path.contains(".import-") || path.contains("backup-") || path.contains(STAGING_PREFIX)
    };
    assert!(!left.keys().any(|path| is_left(path)), "{:?}", left.keys());
    daemon.stop();
}

#[test]
fn a_running_import_keeps_a_second_one_and_the_recovery_away() {
    let home = Home::new("t-u");
    home.write_settings(17.0);
    let archive = home.export(&[Part::Settings]);
    let _preview = home.opened(5, &archive);
    let lock = fs::File::create(home.dirs.config.join(".import-config.lock")).unwrap();
    lock.lock().unwrap();
    assert_eq!(failed(&home.import(5, ImportMode::Merge, &[])), TransferFailure::Busy);
    let swap = Swap::new(&home.dirs.config, "config", 4);
    fs::create_dir_all(swap.new_dir()).unwrap();
    let _present = recover(&home.dirs);
    assert!(swap.work_dir().exists(), "not its to end");
}

#[test]
fn an_export_never_replaces_a_file_and_a_cancelled_one_leaves_none() {
    let home = Home::new("t-e");
    home.write_settings(17.0);
    let path = home.root.join("mine");
    let export = |id| TransferJob::Export { id, path: path.clone(), parts: vec![Part::Settings] };
    assert_eq!(home.do_job(&export(1)), TransferOutcome::Exported { files: 1 });
    let archive = home.root.join("mine.ferrum");
    let bytes = fs::read(&archive).unwrap();
    assert_eq!(failed(&home.do_job(&export(2))), TransferFailure::Exists);
    assert_eq!(fs::read(&archive).unwrap(), bytes);
    // What a helper killed in the middle leaves.
    let partial = recovery::partial(&path, 3);
    fs::write(&partial, "half").unwrap();
    fs::create_dir_all(staging_dir(&home.dirs.data, 3).join("config")).unwrap();
    let discard = TransferJob::Discard { id: 3, path: Some(path.clone()) };
    assert_eq!(home.do_job(&discard), TransferOutcome::Discarded);
    assert!(!partial.exists() && !staging_dir(&home.dirs.data, 3).exists() && archive.exists());
    // Nobody to give the projects.
    let job = TransferJob::Export {
        id: 4,
        path: home.root.join("other.ferrum"),
        parts: vec![Part::Projects],
    };
    assert_eq!(failed(&home.do_job(&job)), TransferFailure::Stopped);
    let left = home.everything().len() + fs::read_dir(home.root.path()).unwrap().count();
    assert_eq!(left, 1 + 4, "the settings; config, data, run and mine.ferrum");
}

#[test]
fn a_settings_file_that_is_not_valid_is_not_exported() {
    let home = Home::new("t-i");
    home.write_config(SETTINGS_FILE, "appearance = 1");
    let path = home.root.join("x.ferrum");
    let job = TransferJob::Export { id: 1, path: path.clone(), parts: vec![Part::Settings] };
    assert_eq!(failed(&home.do_job(&job)), TransferFailure::Failed);
    assert!(!path.exists());
}

/// What the settings limit is told by the import, before anything changes.
#[test]
fn projects_over_the_limits_of_the_settings_are_named_as_such() {
    let home = Home::new("t-n");
    let mut daemon = home.start();
    daemon.project("a name over the limit", &[home.work("front")]);
    let archive = home.export(&[Part::Projects]);
    daemon.stop();
    let other = Home::new("t-o");
    let limit = "schema_version = 1\n[projects.limits]\nmax_name_chars = 16\n";
    other.write_config(SETTINGS_FILE, limit);
    let daemon = other.start();
    let before = other.everything();
    let preview = other.opened(5, &archive);
    let roots = moves(&[(&home.work("front"), &other.work("front"))]);
    assert_eq!(preview.projects.len(), 1);
    let outcome = other.import(5, ImportMode::Merge, &roots);
    assert_eq!(failed(&outcome), TransferFailure::OverLimits);
    let _gone = other.do_job(&TransferJob::Discard { id: 5, path: None });
    assert_eq!(other.everything(), before);
    daemon.stop();
}

/// An archive that no import would take is not written: it is told while the projects are here.
#[test]
fn an_export_of_more_than_an_import_takes_is_refused() {
    let home = Home::new("t-q");
    for _ in 0..=1024 {
        let (file, text) = crashes::project(&home, "p");
        write(&home.dirs.data.join(PROJECTS_DIR).join(file), &text);
    }
    let daemon = home.start();
    let path = home.root.join("x.ferrum");
    let job = TransferJob::Export { id: 1, path: path.clone(), parts: vec![Part::Projects] };
    assert_eq!(failed(&home.do_job(&job)), TransferFailure::TooMany);
    assert!(!path.exists() && !staging_dir(&home.dirs.data, 1).exists());
    daemon.stop();
}
