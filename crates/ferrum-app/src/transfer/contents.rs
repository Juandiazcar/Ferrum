//! What a staging directory holds, checked: the settings, keybindings and themes under `config/`
//! and the projects under `data/`. Only these files are looked at, whatever else an archive has.

use std::collections::{BTreeSet, HashSet};
use std::fs;
use std::path::{Path, PathBuf};

use ferrum_config::archive::Section;
use ferrum_config::store::{parse, read_capped};
use ferrum_config::{
    ConfigError, KEYBINDINGS_FILE, KEYBINDINGS_SCHEMA, Keybindings, SETTINGS_FILE, THEME_SCHEMA,
    THEMES_DIR, Theme, incoming_keybindings, incoming_settings,
};
use ferrum_platform::Dirs;
use ferrum_project::transfer::{
    HISTORY_DIR, ImportMode, MAX_IMPORT_PROJECTS, MAX_IMPORT_ROOTS, MAX_IMPORT_SESSIONS, Part,
    Preview, PreviewProject, RootMove, TransferFailure, history_key, missing_roots, remap,
};
use ferrum_project::{PROJECT_SCHEMA, PROJECTS_DIR, Project, ProjectParts};
use ferrum_ui::Chords;
use ferrum_ui::layout::Platform;

use super::concerns::concerns;
use super::{Step, config_failure, io_failure};

/// Extension of every file Ferrum keeps.
const EXTENSION: &str = "toml";

/// The configuration files an archive can hold, relative to the config directory.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum ConfigFile {
    Settings,
    Keybindings,
}

impl ConfigFile {
    pub(super) const ALL: [Self; 2] = [Self::Settings, Self::Keybindings];

    pub(super) fn name(self) -> &'static str {
        match self {
            Self::Settings => SETTINGS_FILE,
            Self::Keybindings => KEYBINDINGS_FILE,
        }
    }

    /// The text to store for `archive`, merged into `here` when given, and how many shortcuts
    /// were left out because their keys are taken here (`docs/09` §8); checks both.
    pub(super) fn incoming(
        self,
        archive: &str,
        here: Option<&str>,
    ) -> Result<(String, u32), ConfigError> {
        match self {
            Self::Settings => Ok((incoming_settings(archive, here)?, 0)),
            Self::Keybindings => {
                let ours = match here {
                    Some(here) => parse::<Keybindings>(here, &KEYBINDINGS_SCHEMA)?.0,
                    None => Keybindings::default(),
                };
                let mut chords = Chords::new(Platform::current(), &ours);
                // Without a file here the defaults are in use all the same.
                incoming_keybindings(archive, here, |binding| chords.claim(binding))
            }
        }
    }
}

/// The TOML files right in `dir`, by name; none when it is missing. Links are not followed.
pub(super) fn toml_files(dir: &Path) -> Step<BTreeSet<PathBuf>> {
    let entries = match fs::read_dir(dir) {
        Ok(entries) => entries,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(BTreeSet::new()),
        Err(error) => return Err(io_failure(&error)),
    };
    let mut files = BTreeSet::new();
    for entry in entries {
        let entry = entry.map_err(|error| io_failure(&error))?;
        let is_file = entry.file_type().is_ok_and(|kind| kind.is_file());
        let path = entry.path();
        if is_file && path.extension().is_some_and(|extension| extension == EXTENSION) {
            files.insert(path);
        }
    }
    Ok(files)
}

/// The staged file `path`; it was listed, so one that is gone is damage.
pub(super) fn read(path: &Path) -> Step<String> {
    read_capped(path).map_err(|error| config_failure(&error))?.ok_or(TransferFailure::Failed)
}

/// Checks the staged settings, keybindings and themes; adds what there is to `preview`.
pub(super) fn check_config(staging: &Path, preview: &mut Preview) -> Step<()> {
    let config = staging.join(Section::Config.dir_name());
    let mut has_settings = false;
    for file in ConfigFile::ALL {
        let text = read_capped(&config.join(file.name())).map_err(|e| config_failure(&e))?;
        if let Some(text) = text {
            file.incoming(&text, None).map_err(|error| config_failure(&error))?;
            has_settings = true;
        }
    }
    if has_settings {
        preview.parts.push(Part::Settings);
    }
    let themes = toml_files(&config.join(THEMES_DIR))?;
    for theme in &themes {
        parse::<Theme>(&read(theme)?, &THEME_SCHEMA).map_err(|error| config_failure(&error))?;
    }
    preview.themes = u32::try_from(themes.len()).unwrap_or(u32::MAX);
    if !themes.is_empty() {
        preview.parts.push(Part::Themes);
    }
    Ok(())
}

/// The staged projects, still with the directories of the computer they come from; at most the
/// caps of an import, and each a valid project once its directories are moved.
pub(super) fn staged_projects(staging: &Path) -> Step<Vec<ProjectParts>> {
    let files = toml_files(&staging.join(Section::Data.dir_name()).join(PROJECTS_DIR))?;
    if files.len() > MAX_IMPORT_PROJECTS {
        return Err(TransferFailure::TooMany);
    }
    let mut projects = Vec::with_capacity(files.len());
    let mut ids = HashSet::new();
    for file in &files {
        let (parts, _) = parse::<ProjectParts>(&read(file)?, &PROJECT_SCHEMA)
            .map_err(|error| config_failure(&error))?;
        if !ids.insert(parts.id) || !is_valid_elsewhere(&parts, staging) {
            return Err(TransferFailure::BadArchive);
        }
        projects.push(parts);
    }
    let sessions: usize = projects.iter().map(|project| project.sessions.len()).sum();
    let roots: usize = projects.iter().map(|project| project.roots.len()).sum();
    if sessions > MAX_IMPORT_SESSIONS || roots > MAX_IMPORT_ROOTS {
        return Err(TransferFailure::TooMany);
    }
    Ok(projects)
}

/// Whether `parts` is a project apart from where its directories are: with each root moved to a
/// directory of its own below `base` (absolute here) it is one.
fn is_valid_elsewhere(parts: &ProjectParts, base: &Path) -> bool {
    let place = |(index, root): (usize, &PathBuf)| {
        let to = base.join(index.to_string());
        Some(RootMove { from: root.to_str()?.to_owned(), to: to.to_str()?.to_owned() })
    };
    let moves: Option<Vec<RootMove>> = parts.roots.iter().enumerate().map(place).collect();
    let Some(moves) = moves else { return false };
    let mut parts = parts.clone();
    remap(&mut parts, &moves);
    Project::try_from(parts).is_ok()
}

/// Checks everything staged and describes it, and what it would change here.
pub(super) fn describe(dirs: &Dirs, staging: &Path) -> Step<Preview> {
    let mut preview = Preview::default();
    check_config(staging, &mut preview)?;
    let projects = staged_projects(staging)?;
    if !projects.is_empty() {
        preview.parts.push(Part::Projects);
        if has_history(staging) {
            preview.parts.push(Part::Scrollback);
        }
    }
    preview.missing_roots = missing_roots(&projects);
    preview.merge = concerns(dirs, (staging, &projects), ImportMode::Merge)?;
    preview.replace = concerns(dirs, (staging, &projects), ImportMode::Replace)?;
    preview.projects = projects
        .into_iter()
        .map(|project| PreviewProject {
            name: project.name,
            sessions: u32::try_from(project.sessions.len()).unwrap_or(u32::MAX),
        })
        .collect();
    if preview.parts.is_empty() {
        return Err(TransferFailure::BadArchive); // nothing of Ferrum's is in it
    }
    Ok(preview)
}

fn has_history(staging: &Path) -> bool {
    let entries = fs::read_dir(staging.join(HISTORY_DIR)).into_iter().flatten();
    entries.filter_map(Result::ok).any(|entry| history_key(&entry.path()).is_some())
}
