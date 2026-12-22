//! An export (`FR-DATA-002`): the chosen files are copied to the staging directory, packed next
//! to the destination under a temporary name and moved there once complete, never over a file.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use ferrum_config::THEMES_DIR;
use ferrum_config::archive::{ARCHIVE_EXTENSION, ExportSources, Section, export_archive};
use ferrum_config::store::{move_without_overwrite, read_capped, write_atomic};
use ferrum_platform::Dirs;
use ferrum_platform::private_fs::{create_private_dir, create_private_file};
use ferrum_project::transfer::{
    HISTORY_DIR, Part, Preview, TransferFailure, TransferOutcome, staging_dir,
};
use ferrum_proto::{ClientMessage, StageScope};

use super::contents::{ConfigFile, check_config, read, staged_projects, toml_files};
use super::link::{Link, REQUEST};
use super::recovery::{note_partial, partial, sweep_stale};
use super::{Step, archive_failure, config_failure, io_failure, limits, remove_dir};

/// Writes the archive `path` with `parts`.
pub(super) fn export(
    dirs: &Dirs,
    id: u64,
    (path, parts): (&Path, &[Part]),
) -> Step<TransferOutcome> {
    let target = with_extension(path);
    if !target.is_absolute() {
        return Err(TransferFailure::Failed);
    }
    if fs::symlink_metadata(&target).is_ok() {
        return Err(TransferFailure::Exists);
    }
    sweep_stale(&dirs.data);
    let staging = staging_dir(&dirs.data, id);
    let done = stage(dirs, (&staging, id), parts).and_then(|()| {
        let partial = partial(path, id);
        // First, so that a crash leaves no half archive that nobody knows of.
        note_partial(&staging, &partial).map_err(|error| io_failure(&error))?;
        let packed = pack(dirs, &staging, &partial).and_then(|files| {
            move_without_overwrite(&partial, &target).map_err(|error| match error.kind() {
                io::ErrorKind::AlreadyExists => TransferFailure::Exists,
                _ => io_failure(&error),
            })?;
            Ok(files)
        });
        if packed.is_err() {
            let _none = fs::remove_file(&partial); // it may not have been created
        }
        packed
    });
    let _left = remove_dir(&staging); // the archive is what counts; a later transfer sweeps it
    done.map(|files| TransferOutcome::Exported { files })
}

/// `path` with the archive extension added when it has another one or none.
fn with_extension(path: &Path) -> PathBuf {
    if path.extension().is_some_and(|extension| extension.eq_ignore_ascii_case(ARCHIVE_EXTENSION)) {
        return path.to_path_buf();
    }
    let mut name = path.as_os_str().to_owned();
    name.push(".");
    name.push(ARCHIVE_EXTENSION);
    PathBuf::from(name)
}

/// Copies what `parts` name to the staging directory: the UI's files here, the daemon's by it.
fn stage(dirs: &Dirs, (staging, id): (&Path, u64), parts: &[Part]) -> Step<()> {
    fs::create_dir_all(&dirs.data).map_err(|error| io_failure(&error))?;
    let config = staging.join(Section::Config.dir_name());
    for dir in [staging, &config, &staging.join(HISTORY_DIR)] {
        create_private_dir(dir).map_err(|error| io_failure(&error))?;
    }
    if parts.contains(&Part::Settings) {
        for name in ConfigFile::ALL.map(ConfigFile::name) {
            let text = read_capped(&dirs.config.join(name)).map_err(|e| config_failure(&e))?;
            if let Some(text) = text {
                write(&config.join(name), &text)?;
            }
        }
    }
    if parts.contains(&Part::Themes) {
        for theme in toml_files(&dirs.config.join(THEMES_DIR))? {
            let name = theme.file_name().unwrap_or_default();
            write(&config.join(THEMES_DIR).join(name), &read(&theme)?)?;
        }
    }
    // An archive that cannot be imported again is no export: a file edited into something
    // unusable is found now.
    check_config(staging, &mut Preview::default()).map_err(|_| TransferFailure::Failed)?;
    if !parts.contains(&Part::Projects) {
        return Ok(());
    }
    let scope = if parts.contains(&Part::Scrollback) {
        StageScope::ProjectsAndHistory
    } else {
        StageScope::Projects
    };
    let message = ClientMessage::StageProjects { request: REQUEST, transfer: id, scope };
    Link::open(&dirs.runtime)?.ask(&message)?;
    // Nor is one with more than an import takes.
    staged_projects(staging).map(drop).map_err(|failure| match failure {
        TransferFailure::TooMany => TransferFailure::TooMany,
        _ => TransferFailure::Failed,
    })
}

fn write(path: &Path, text: &str) -> Step<()> {
    write_atomic(path, text.as_bytes()).map_err(|error| config_failure(&error))
}

/// Packs the staging directory into the new file `partial`; the files packed.
fn pack(dirs: &Dirs, staging: &Path, partial: &Path) -> Step<u32> {
    let config = staging.join(Section::Config.dir_name());
    let projects = staging.join(Section::Data.dir_name());
    let history = staging.join(HISTORY_DIR);
    let has_history = fs::read_dir(&history).is_ok_and(|mut entries| entries.next().is_some());
    let sources = ExportSources {
        config_dir: &config,
        data_dir: &projects,
        scrollback_dir: has_history.then_some(history.as_path()),
    };
    let file = create_private_file(partial).map_err(|error| io_failure(&error))?;
    let summary =
        export_archive(&sources, &file, &limits(dirs)).map_err(|error| archive_failure(&error))?;
    file.sync_all().map_err(|error| io_failure(&error))?;
    Ok(summary.files)
}
