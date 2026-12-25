use ferrum_config::{MaxNameChars, Settings, store};
use ferrum_project::transfer::{MAX_IMPORT_SESSIONS, READY_DIR, staging_dir};
use ferrum_project::{
    Arrangement, PROJECT_SCHEMA, Project, ProjectId, ProjectKind, ProjectParts, Recipe,
    RecipeSession, SessionEntry, SessionKey,
};
use ferrum_proto::ImportMode;
use ferrum_testkit::temp::TempDir;

use super::*;
use crate::projects::{order_text, project_files};

mod searching;

const TRANSFER: u64 = 9;

/// What is wrong, and how a test makes it so.
type Spoiled<T> = (&'static str, fn(&T));

/// A data directory with staged files under it.
struct Stage {
    data: TempDir,
}

impl Stage {
    fn new(label: &str) -> Self {
        let data = TempDir::new(label).unwrap();
        let stage = Self { data };
        fs::create_dir_all(stage.ready().join(PROJECTS_DIR)).unwrap();
        fs::create_dir_all(stage.staging().join(HISTORY_DIR)).unwrap();
        stage
    }

    fn staging(&self) -> PathBuf {
        staging_dir(self.data.path(), TRANSFER)
    }

    fn ready(&self) -> PathBuf {
        self.staging().join(READY_DIR)
    }

    /// Stages `project`; the history of each session holds its old number.
    fn add(&self, project: &Project) {
        write(&self.ready(), project);
        for session in project.sessions() {
            let key = session.key.0;
            let path = self.staging().join(HISTORY_DIR).join(history_file(key));
            fs::write(path, key.to_string()).unwrap();
        }
    }

    /// Puts `project` among the ones here.
    fn have(&self, project: &Project) {
        fs::create_dir_all(self.data.join(PROJECTS_DIR)).unwrap();
        write(self.data.path(), project);
    }

    fn job(&self, mode: ImportMode) -> ImportJob {
        let here = Projects::load(self.data.path()).unwrap();
        ImportJob {
            data_dir: self.data.path().to_path_buf(),
            settings_file: self.data.join("settings.toml"),
            settings: Settings::default(),
            transfer: TRANSFER,
            mode,
            order: here.order().to_vec(),
            has_scratch: here.scratch().is_some(),
            next_session: 10,
        }
    }

    fn names(&self) -> Vec<String> {
        let here = Projects::load(self.data.path()).unwrap();
        assert_eq!(here.set_aside.len(), 0);
        here.ordered().map(|project| project.name().to_owned()).collect()
    }
}

/// The whole import, and in how many slices it went.
fn import_sliced(job: ImportJob) -> (Result<Imported, ImportError>, usize) {
    ended(&mut Import::new(job))
}

/// The end of `import`, and after how many slices more.
fn ended(import: &mut Import) -> (Result<Imported, ImportError>, usize) {
    for slices in 1.. {
        match import.advance() {
            Ok(None) => {}
            Ok(Some(imported)) => return (Ok(imported), slices),
            Err(error) => return (Err(error), slices),
        }
    }
    unreachable!()
}

fn import(job: ImportJob) -> Result<Imported, ImportError> {
    import_sliced(job).0
}

fn write(dir: &Path, project: &Project) {
    let text = store::to_toml_string(project, &PROJECT_SCHEMA).unwrap();
    fs::write(dir.join(PROJECTS_DIR).join(project.id().file_name()), text).unwrap();
}

fn project(name: &str, sessions: &[u64], edit: impl FnOnce(&mut ProjectParts)) -> Project {
    let made = Project::new(ProjectId::new_random(), vec![std::env::temp_dir()]).unwrap();
    let mut parts = made.into_parts();
    parts.name = name.into();
    parts.sessions = sessions.iter().map(|&k| SessionEntry::new(SessionKey(k), 0)).collect();
    let keys: Vec<SessionKey> = sessions.iter().map(|&k| SessionKey(k)).collect();
    let recipe = keys.iter().map(|_| RecipeSession::new("s", 0)).collect();
    parts.layout = Recipe::new(recipe, Arrangement::SideBySide).layout(&keys);
    edit(&mut parts);
    Project::try_from(parts).unwrap()
}

fn keys(project: &Project) -> Vec<u64> {
    project.sessions().iter().map(|session| session.key.0).collect()
}

#[test]
fn a_replace_takes_the_archive_and_keeps_a_backup() {
    let stage = Stage::new("import-replace");
    stage.have(&project("old", &[3], |_| {}));
    let (a, b) = (project("a", &[3, 4], |_| {}), project("b", &[8], |_| {}));
    stage.add(&a);
    stage.add(&b);
    let order = order_text(vec![b.id(), a.id()]);
    fs::write(stage.ready().join(ORDER_FILE), order).unwrap();

    let imported = import(stage.job(ImportMode::Replace)).unwrap();
    assert_eq!(stage.names(), ["b", "a"]);
    let numbers: Vec<_> = imported.projects.iter().map(keys).collect();
    assert_eq!(numbers, [vec![10], vec![11, 12]], "numbered after the sessions here");
    let layout = imported.projects[1].layout().unwrap().sessions();
    assert_eq!(layout, [SessionKey(11), SessionKey(12)]);
    let data = stage.data.path();
    assert_eq!(waiting_histories(data), [10, 11, 12].into());
    assert_eq!(imported.histories, waiting_histories(data));
    let histories = [10, 11, 12].map(|id| fs::read_to_string(history_path(data, id)).unwrap());
    assert_eq!(histories, ["8", "3", "4"], "each history follows its session");
    let backup = Swap::new(data, DATA_PART, TRANSFER).backup_dir();
    let old = project_files(&backup.join(PROJECTS_DIR)).unwrap();
    assert_eq!(old.len(), 1);
}

/// Those the archive's order does not name come after the others, by name and, of one name, by id.
#[test]
fn staged_projects_without_a_place_are_imported_by_name() {
    let stage = Stage::new("import-order");
    let names = ["b", "a", "b", "c", "b", "a", "z", "b", "y"];
    let mut staged = names.map(|name| project(name, &[], |_| {}));
    for project in &staged {
        stage.add(project);
    }
    let order = [staged[6].id(), staged[8].id()];
    fs::write(stage.ready().join(ORDER_FILE), order_text(order.to_vec())).unwrap();
    staged.sort_by_key(|project| {
        let place = order.iter().position(|&id| id == project.id()).unwrap_or(order.len());
        (place, project.name().to_owned(), project.id())
    });
    let imported = import(stage.job(ImportMode::Replace)).unwrap();
    let ids = |projects: &[Project]| projects.iter().map(Project::id).collect::<Vec<_>>();
    assert_eq!(ids(&imported.projects), ids(&staged));
    assert_eq!(Projects::load(stage.data.path()).unwrap().order(), ids(&staged), "and on disk");
}

#[test]
fn a_merge_adds_the_projects_that_are_not_here() {
    let stage = Stage::new("import-merge");
    let scratch = |parts: &mut ProjectParts| parts.kind = ProjectKind::Scratch;
    let here = project("here", &[1], scratch);
    stage.have(&here);
    let mut changed = here.clone().into_parts();
    changed.name = "changed".into();
    stage.add(&Project::try_from(changed).unwrap());
    stage.add(&project("new", &[2], scratch));
    let imported = import(stage.job(ImportMode::Merge)).unwrap();
    assert_eq!(stage.names(), ["here", "new"], "what is here stays, first");
    assert_eq!(imported.projects.len(), 1);
    assert_eq!(imported.projects[0].kind(), ProjectKind::Regular, "one Scratch at most");
    assert_eq!(keys(&imported.projects[0]), [10]);
    assert_eq!(waiting_histories(stage.data.path()), [10].into(), "only of the new project");
}

/// Whatever is wrong with the staged files, nothing here changes.
#[test]
fn unusable_staged_files_change_nothing() {
    let spoil: [Spoiled<Stage>; 4] = [
        ("not a project", |s| {
            fs::write(s.ready().join(PROJECTS_DIR).join("x.toml"), "name = 1").unwrap();
        }),
        ("the same project twice", |s| {
            let file = project_files(&s.ready().join(PROJECTS_DIR)).unwrap().remove(0);
            fs::copy(&file, s.ready().join(PROJECTS_DIR).join("copy.toml")).unwrap();
        }),
        ("a broken order", |s| fs::write(s.ready().join(ORDER_FILE), "order = 1").unwrap()),
        ("no project", |s| fs::remove_dir_all(s.ready()).unwrap()),
    ];
    for (what, spoil) in spoil {
        let stage = Stage::new("import-spoiled");
        stage.have(&project("here", &[1], |_| {}));
        stage.add(&project("new", &[2], |_| {}));
        spoil(&stage);
        let error = import(stage.job(ImportMode::Replace)).unwrap_err();
        assert_eq!(error.result(), TransferResult::Refused, "{what}");
        assert_eq!(stage.names(), ["here"], "{what}");
        assert_eq!(Swap::pending(stage.data.path(), DATA_PART).unwrap(), [], "{what}");
    }
}

#[test]
fn too_many_sessions_are_refused() {
    let stage = Stage::new("import-many");
    let many: Vec<u64> = (0..=MAX_IMPORT_SESSIONS as u64).collect();
    stage.add(&project("many", &many, |parts| parts.layout = None));
    let error = import(stage.job(ImportMode::Merge)).unwrap_err();
    assert_eq!(error.result(), TransferResult::Refused);
}

/// A write or a move that fails (a full disk, no permission) undoes everything.
#[test]
fn a_failure_while_writing_changes_nothing() {
    let block: [Spoiled<Path>; 2] = [
        ("while preparing", |data| fs::write(data.join(".import-data-9"), "").unwrap()),
        // The commit cannot end: its backup exists.
        ("while moving", |data| fs::create_dir(data.join("backup-9-data")).unwrap()),
    ];
    for (what, block) in block {
        let stage = Stage::new("import-failed");
        stage.have(&project("here", &[1], |_| {}));
        stage.add(&project("new", &[2], |_| {}));
        block(stage.data.path());
        let error = import(stage.job(ImportMode::Replace)).unwrap_err();
        assert_eq!(error.result(), TransferResult::Failed, "{what}");
        assert_eq!(stage.names(), ["here"], "{what}");
        assert_eq!(waiting_histories(stage.data.path()), HashSet::new(), "{what}");
    }
}

/// An import that was swapped in but never committed belongs to the past: it is undone before
/// the next one, not after it.
#[test]
fn an_import_ends_the_one_a_crash_left() {
    let stage = Stage::new("import-left");
    stage.have(&project("here", &[1], |_| {}));
    stage.add(&project("new", &[2], |_| {}));
    let job = stage.job(ImportMode::Merge);
    let left = Swap::new(stage.data.path(), DATA_PART, 4);
    fs::create_dir_all(left.new_dir().join(PROJECTS_DIR)).unwrap();
    left.apply(&[PROJECTS_DIR.to_owned()]).unwrap();
    import(job).unwrap();
    recover(stage.data.path());
    assert_eq!(stage.names(), ["here", "new"]);
    assert_eq!(Swap::pending(stage.data.path(), DATA_PART).unwrap(), []);
}

/// Who ends an import takes the lock, removes the staging directory and looks at what happened:
/// a job that had not started does nothing then, and one under way is waited for.
#[test]
fn an_import_and_its_recovery_exclude_each_other() {
    let stage = Stage::new("import-lock");
    stage.have(&project("here", &[1], |_| {}));
    stage.add(&project("new", &[2], |_| {}));
    let data = stage.data.path();
    let held = swap::lock(data, DATA_PART, Duration::ZERO).unwrap().unwrap();
    let error = import(stage.job(ImportMode::Replace)).unwrap_err();
    assert_eq!(error.result(), TransferResult::Busy);
    drop(held);
    let mut running = Import::new(stage.job(ImportMode::Replace));
    let mut slices = 0;
    while running.advance().unwrap().is_none() {
        assert!(swap::lock(data, DATA_PART, Duration::ZERO).unwrap().is_none(), "held");
        slices += 1;
        assert!(slices < 1_000);
    }
    drop(running);
    assert!(swap::lock(data, DATA_PART, Duration::ZERO).unwrap().is_some(), "released");
    let late = stage.job(ImportMode::Replace);
    fs::remove_dir_all(stage.staging()).unwrap();
    assert_eq!(import(late).unwrap_err().result(), TransferResult::Refused);
    assert_eq!(stage.names(), ["new"]);
}

/// `docs/05` §5: slices, and a cancel between two of them leaves nothing.
#[test]
fn an_import_of_many_projects_goes_in_slices_and_can_be_cancelled() {
    const MANY: usize = 200;
    let stage = Stage::new("import-slices");
    stage.have(&project("here", &[1], |_| {}));
    for index in 0..MANY {
        stage.add(&project(&format!("p{index}"), &[], |_| {}));
    }
    let new_dir = Swap::new(stage.data.path(), DATA_PART, TRANSFER).new_dir();
    let mut cancelled = Import::new(stage.job(ImportMode::Replace));
    while !new_dir.is_dir() {
        assert!(cancelled.advance().unwrap().is_none(), "it ended before it could be cancelled");
    }
    cancelled.cancel();
    assert!(matches!(ended(&mut cancelled).0, Err(ImportError::Cancelled)));
    drop(cancelled);
    assert_eq!(stage.names(), ["here"]);
    assert_eq!(Swap::pending(stage.data.path(), DATA_PART).unwrap(), []);
    let (imported, slices) = import_sliced(stage.job(ImportMode::Replace));
    assert_eq!(imported.unwrap().projects.len(), MANY);
    assert!(slices > 1, "one slice");
    assert_eq!(stage.names().len(), MANY);
}

/// `docs/05` §5: no slice does the moves of many projects at once, whichever way they go; and a
/// cancel after any slice, the last one before the commit included, leaves everything as it was.
/// The steps are counted, not timed: a slice ends after the step that fills it.
#[test]
fn an_import_can_be_cancelled_between_any_two_moves() {
    const MANY: u64 = 40;
    for mode in [ImportMode::Merge, ImportMode::Replace] {
        let staged = || {
            let stage = Stage::new("import-moves");
            stage.have(&project("here", &[1], |_| {}));
            (0..MANY).for_each(|n| stage.add(&project(&format!("p{n}"), &[n], |_| {})));
            stage
        };
        let mut steps = 0;
        let (stage, mut whole) = (staged(), None);
        let mut import = Import::new(stage.job(mode));
        while whole.is_none() {
            whole = import.step().unwrap();
            steps += 1;
        }
        // A read, a write and a history each; and a merge moves each file.
        let moves = if mode == ImportMode::Merge { 4 * MANY } else { 3 * MANY };
        assert!(steps > moves, "{mode:?}: {steps}");
        for stop in (1..steps).filter(|stop| stop % 7 == 0 || stop + 4 > steps) {
            let stage = staged();
            let mut import = Import::new(stage.job(mode));
            for _ in 0..stop {
                assert!(import.step().unwrap().is_none());
            }
            import.cancel();
            let error = ended(&mut import).0.unwrap_err();
            assert!(matches!(error, ImportError::Cancelled), "{mode:?} {stop}: {error:?}");
            assert_eq!(stage.names(), ["here"], "{mode:?} {stop}");
            assert_eq!(waiting_histories(stage.data.path()), HashSet::new(), "{mode:?} {stop}");
            assert_eq!(Swap::pending(stage.data.path(), DATA_PART).unwrap(), [], "{stop}");
        }
    }
}

/// The settings are the ones the helper has just put in place, limits included.
#[test]
fn the_imported_settings_come_along_and_limit_the_projects() {
    let stage = Stage::new("import-limits");
    stage.have(&project("here", &[1], |_| {}));
    stage.add(&project("a name far too long", &[2], |_| {}));
    let mut settings = Settings::default();
    settings.projects.limits.max_name_chars = MaxNameChars::new(16).unwrap();
    settings.save(&stage.data.join("settings.toml")).unwrap();
    let error = import(stage.job(ImportMode::Merge)).unwrap_err();
    assert_eq!(error.result(), TransferResult::Refused);
    assert_eq!(stage.names(), ["here"]);
    settings.projects.limits.max_name_chars = MaxNameChars::new(19).unwrap();
    settings.save(&stage.data.join("settings.toml")).unwrap();
    assert_eq!(import(stage.job(ImportMode::Merge)).unwrap().settings, settings);
}

#[test]
fn without_a_usable_settings_file_the_ones_in_force_stay() {
    for text in [None, Some("appearance = 1")] {
        let stage = Stage::new("import-noset");
        stage.add(&project("new", &[2], |_| {}));
        if let Some(text) = text {
            fs::write(stage.data.join("settings.toml"), text).unwrap();
        }
        let mut job = stage.job(ImportMode::Merge);
        job.settings.appearance.cursor_blink = !job.settings.appearance.cursor_blink;
        let expected = job.settings.clone();
        assert_eq!(import(job).unwrap().settings, expected);
    }
}

/// A cancelled export has no staging directory any more: it is not made again.
#[test]
fn an_export_without_its_staging_directory_is_refused() {
    let data = TempDir::new("stage-gone").unwrap();
    let staging = staging_dir(data.path(), TRANSFER);
    assert!(stage(&[], &staging.join("data")).is_err());
    assert!(!staging.exists());
}

/// A disk that stayed full: neither the moves nor their undo ended, and the user went on. The
/// next start brings the projects back, and the ones made meanwhile are kept apart.
#[test]
fn a_project_made_before_the_undo_is_kept_and_does_not_stop_it() {
    for is_new_in_place in [false, true] {
        let stage = Stage::new("import-made");
        let data = stage.data.path();
        stage.have(&project("here", &[1], |_| {}));
        let swap = Swap::new(data, DATA_PART, TRANSFER);
        fs::create_dir_all(swap.new_dir().join(PROJECTS_DIR)).unwrap();
        write(&swap.new_dir(), &project("new", &[2], |_| {}));
        swap.start(&[PROJECTS_DIR.to_owned()]).unwrap();
        if is_new_in_place {
            swap.step(PROJECTS_DIR).unwrap();
        } else {
            let old = swap.work_dir().join("old");
            fs::create_dir(&old).unwrap();
            fs::rename(data.join(PROJECTS_DIR), old.join(PROJECTS_DIR)).unwrap();
        }
        stage.have(&project("made", &[3], |_| {}));
        recover(data);
        assert_eq!(stage.names(), ["here"], "{is_new_in_place}");
        assert_eq!(Swap::pending(data, DATA_PART).unwrap(), []);
        let kept = Projects::load(&swap.changed_dir()).unwrap();
        assert!(kept.ordered().any(|project| project.name() == "made"), "{is_new_in_place}");
    }
}
