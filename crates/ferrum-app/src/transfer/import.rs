//! An import (`FR-DATA-003`): [`open`] unpacks the archive into the staging directory, checks all
//! of it and describes it; nothing of the user's changes. [`import`] then puts it in place, all
//! or nothing: the settings, keybindings and themes are swapped but not committed, the daemon
//! puts the projects in place, and its answer commits the first swap or undoes it
//! (`ferrum_config::swap`). Without an answer, or after a crash between the two, `recovery.rs` ends
//! it: the daemon's backup tells whether the projects are in place.

use std::fs::{self, File};
use std::io;
use std::path::{Path, PathBuf};
use std::time::Duration;

use ferrum_config::archive::{Section, import_archive};
use ferrum_config::store::{read_capped, to_toml_string, write_atomic};
use ferrum_config::swap::{self, Swap};
use ferrum_config::{ConfigError, SETTINGS_FILE, THEMES_DIR};
use ferrum_platform::Dirs;
use ferrum_platform::private_fs::create_private_dir;
use ferrum_project::transfer::{
    DATA_PART, ImportMode, Part, READY_DIR, RootMove, TransferFailure, TransferOutcome, remap,
    staging_dir,
};
use ferrum_project::{ORDER_FILE, PROJECT_SCHEMA, PROJECTS_DIR, Project};
use ferrum_proto::ClientMessage;

use super::contents::{ConfigFile, describe, read, staged_projects, toml_files};
use super::link::{Link, REQUEST};
use super::recovery::{CONFIG_PART, settle, sweep_stale};
use super::{
    PRIVATE_FS, Step, archive_failure, config_failure, io_failure, limits, remove_dir, settings_in,
};

/// A configuration file that says nothing.
const EMPTY_FILE: &str = "schema_version = 1\n";

/// Unpacks `path` as transfer `id` and describes it; a failure leaves nothing behind.
pub(super) fn open(dirs: &Dirs, id: u64, path: &Path) -> Step<TransferOutcome> {
    let archive = File::open(path).map_err(|_| TransferFailure::Unreadable)?;
    if !archive.metadata().is_ok_and(|meta| meta.is_file()) {
        return Err(TransferFailure::Unreadable);
    }
    sweep_stale(&dirs.data);
    fs::create_dir_all(&dirs.data).map_err(|error| io_failure(&error))?;
    let staging = staging_dir(&dirs.data, id);
    import_archive(archive, &staging, &limits(dirs), PRIVATE_FS)
        .map_err(|error| archive_failure(&error))?;
    let described = describe(dirs, &staging);
    if described.is_err() {
        let _left = remove_dir(&staging); // a later transfer sweeps it
    }
    described.map(TransferOutcome::Opened)
}

/// Imports what [`open`] unpacked as transfer `id`. The staging directory stays when only the
/// directories have to be chosen again ([`TransferFailure::BadRoots`]).
pub(super) fn import(
    dirs: &Dirs,
    id: u64,
    (mode, roots): (ImportMode, &[RootMove]),
) -> Step<TransferOutcome> {
    fs::create_dir_all(&dirs.config).map_err(|error| io_failure(&error))?;
    let lock = swap::lock(&dirs.config, CONFIG_PART, Duration::ZERO);
    let _lock = lock.map_err(|error| io_failure(&error))?.ok_or(TransferFailure::Busy)?;
    // One that was cut short would be undone later, over this one.
    settle(dirs).map_err(|error| match error.kind() {
        io::ErrorKind::WouldBlock => TransferFailure::Busy,
        _ => io_failure(&error),
    })?;
    let staging = staging_dir(&dirs.data, id);
    if !staging.is_dir() {
        return Err(TransferFailure::Failed); // swept: the archive has to be opened again
    }
    let done = place(dirs, (&staging, id), (mode, roots));
    match done {
        // The daemon may still be reading it; a later transfer sweeps it.
        Err(TransferFailure::BadRoots | TransferFailure::Interrupted) => {}
        _ => {
            let _left = remove_dir(&staging);
        }
    }
    done
}

/// The two swaps, in an order that can always be ended: see the module's documentation.
fn place(
    dirs: &Dirs,
    (staging, id): (&Path, u64),
    (mode, roots): (ImportMode, &[RootMove]),
) -> Step<TransferOutcome> {
    let projects = ready(staging, roots)?;
    // The daemon is asked for before anything changes: one too old is found now.
    let link = (!projects.is_empty()).then(|| Link::open(&dirs.runtime)).transpose()?;
    let swap = Swap::new(&dirs.config, CONFIG_PART, id);
    let applied = prepare(dirs, (staging, &swap), mode).and_then(|prepared| {
        within_limits(dirs, (&swap, &projects), mode)?;
        swap.apply(&prepared.entries).map_err(|error| io_failure(&error))?;
        Ok(prepared)
    });
    let prepared = applied.map_err(|failure| {
        let _left = swap.discard(); // nothing when a move could not be undone
        after_undo(dirs, &swap, failure)
    })?;
    let mut parts = prepared.parts();
    if let Some(link) = link {
        ask(link, id, mode).or_else(|failure| end(dirs, &swap, failure))?;
        parts.push(Part::Projects);
    }
    swap.commit().map_err(|_| TransferFailure::Interrupted)?;
    let projects = Swap::new(&dirs.data, DATA_PART, id);
    Ok(TransferOutcome::Imported {
        parts,
        skipped_shortcuts: prepared.skipped_shortcuts,
        backups: [swap, projects].iter().filter_map(kept_backup).collect(),
    })
}

/// Ends the import whose settings are applied when the daemon did not say that its part is done:
/// it refused, or it is gone and may have done it or not.
pub(super) fn end(dirs: &Dirs, swap: &Swap, failure: TransferFailure) -> Step<()> {
    let ended = match failure {
        TransferFailure::Stopped => settle(dirs),
        _ => swap.roll_back(),
    };
    ended.map_err(|_| TransferFailure::Interrupted)?;
    if swap.is_committed() { Ok(()) } else { Err(after_undo(dirs, swap, failure)) }
}

/// `failure`, unless the import is not undone, or it is but something changed meanwhile.
fn after_undo(dirs: &Dirs, swap: &Swap, failure: TransferFailure) -> TransferFailure {
    let projects = Swap::new(&dirs.data, DATA_PART, swap.id());
    if swap.is_started() || projects.is_started() {
        TransferFailure::Interrupted
    } else if swap.changed_dir().exists() || projects.changed_dir().exists() {
        TransferFailure::Kept
    } else {
        failure
    }
}

/// Has the daemon put its part of import `id` in place.
fn ask(link: Link, id: u64, mode: ImportMode) -> Step<()> {
    let mode = match mode {
        ImportMode::Merge => ferrum_proto::ImportMode::Merge,
        ImportMode::Replace => ferrum_proto::ImportMode::Replace,
    };
    link.ask(&ClientMessage::ImportProjects { request: REQUEST, transfer: id, mode })
}

/// Whether the projects that would be added are within the limits of the settings that would be
/// in force. The daemon checks the same and refuses; this says why.
fn within_limits(dirs: &Dirs, (swap, projects): (&Swap, &[Project]), mode: ImportMode) -> Step<()> {
    let brought = swap.new_dir();
    let brings_settings = brought.join(SETTINGS_FILE).exists();
    let settings = settings_in(if brings_settings { &brought } else { &dirs.config });
    let here = dirs.data.join(PROJECTS_DIR);
    let is_added = |project: &&Project| {
        mode == ImportMode::Replace || !here.join(project.id().file_name()).exists()
    };
    let mut added = projects.iter().filter(is_added);
    let is_within = |project: &Project| project.check_limits(&settings.projects.limits).is_ok();
    if added.all(is_within) { Ok(()) } else { Err(TransferFailure::OverLimits) }
}

/// The backup of `swap` when it keeps something; an empty one is removed, unless it still tells
/// that the swap was committed.
fn kept_backup(swap: &Swap) -> Option<PathBuf> {
    let dir = swap.backup_dir();
    let is_removed = !swap.work_dir().exists() && fs::remove_dir(&dir).is_ok();
    (!is_removed && dir.is_dir()).then_some(dir)
}

/// Writes the projects with their directories moved to where the daemon takes them; the projects,
/// none when the archive has none.
fn ready(staging: &Path, roots: &[RootMove]) -> Step<Vec<Project>> {
    let ready = staging.join(READY_DIR);
    remove_dir(&ready)?; // of an attempt with other directories
    let mut projects = Vec::new();
    for mut parts in staged_projects(staging)? {
        remap(&mut parts, roots);
        let project = Project::try_from(parts).map_err(|_| TransferFailure::BadRoots)?;
        let text = to_toml_string(&project, &PROJECT_SCHEMA).map_err(|e| config_failure(&e))?;
        write(&ready.join(PROJECTS_DIR).join(project.id().file_name()), &text)?;
        projects.push(project);
    }
    let order = staging.join(Section::Data.dir_name()).join(ORDER_FILE);
    if let Some(text) = read_capped(&order).map_err(|error| config_failure(&error))?
        && !projects.is_empty()
    {
        write(&ready.join(ORDER_FILE), &text)?;
    }
    Ok(projects)
}

fn write(path: &Path, text: &str) -> Step<()> {
    write_atomic(path, text.as_bytes()).map_err(|error| config_failure(&error))
}

/// The new settings, keybindings and themes, beside the ones here.
#[derive(Default)]
struct Prepared {
    /// What they replace.
    entries: Vec<String>,
    skipped_shortcuts: u32,
}

impl Prepared {
    fn parts(&self) -> Vec<Part> {
        let has = |is: fn(&str) -> bool| self.entries.iter().any(|entry| is(entry));
        let settings = has(|entry| !entry.starts_with(THEMES_DIR)).then_some(Part::Settings);
        let themes = has(|entry| entry.starts_with(THEMES_DIR)).then_some(Part::Themes);
        settings.into_iter().chain(themes).collect()
    }
}

/// Writes the new settings, keybindings and themes. What the archive does not have is not
/// touched.
fn prepare(dirs: &Dirs, (staging, swap): (&Path, &Swap), mode: ImportMode) -> Step<Prepared> {
    for dir in [swap.work_dir(), swap.new_dir()] {
        create_private_dir(&dir).map_err(|error| io_failure(&error))?;
    }
    let (archive, new) = (staging.join(Section::Config.dir_name()), swap.new_dir());
    let read_here = |path: &Path| match mode {
        // A file that is not here yet is merged into as an empty one: the default shortcuts are
        // here all the same.
        ImportMode::Merge => Ok(Some(read_capped(path)?.unwrap_or_else(|| EMPTY_FILE.to_owned()))),
        ImportMode::Replace => Ok(None),
    };
    let mut prepared = Prepared::default();
    for file in ConfigFile::ALL {
        let text = read_capped(&archive.join(file.name())).map_err(|e| config_failure(&e))?;
        let Some(text) = text else { continue };
        let (merged, skipped) = read_here(&dirs.config.join(file.name()))
            .and_then(|here| file.incoming(&text, here.as_deref()))
            .map_err(|error| here_failure(&error))?;
        write(&new.join(file.name()), &merged)?;
        prepared.entries.push(file.name().to_owned());
        prepared.skipped_shortcuts = prepared.skipped_shortcuts.saturating_add(skipped);
    }
    prepare_themes(dirs, (&archive, swap), mode, &mut prepared.entries)?;
    Ok(prepared)
}

fn prepare_themes(
    dirs: &Dirs,
    (archive, swap): (&Path, &Swap),
    mode: ImportMode,
    entries: &mut Vec<String>,
) -> Step<()> {
    let themes = toml_files(&archive.join(THEMES_DIR))?;
    for theme in &themes {
        let name = theme.file_name().and_then(|name| name.to_str()).unwrap_or_default();
        let entry = format!("{THEMES_DIR}/{name}");
        if mode == ImportMode::Merge && dirs.config.join(&entry).exists() {
            continue; // what is here stays
        }
        write(&swap.new_dir().join(&entry), &read(theme)?)?;
        entries.push(entry);
    }
    if mode == ImportMode::Replace && !themes.is_empty() {
        entries.retain(|entry| !entry.starts_with(THEMES_DIR));
        entries.push(THEMES_DIR.to_owned());
    }
    Ok(())
}

/// The archive's files were checked when it was opened, so what does not merge is the file here.
fn here_failure(error: &ConfigError) -> TransferFailure {
    match config_failure(error) {
        TransferFailure::DiskFull => TransferFailure::DiskFull,
        _ => TransferFailure::Failed,
    }
}
