//! Moving everything to another computer (`FR-DATA-002`, `FR-DATA-003`): what an export or an
//! import is asked to do and what it answers, shared by the dialogs, the helper process that
//! does the work and the daemon; and the remapping of a project's directories, written on
//! either Windows or Unix, to the ones of this computer.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::project::ProjectParts;

/// Directory below the data directory with the history of imported sessions, one file per
/// session, until the session starts and takes it.
pub const HISTORY_DIR: &str = "scrollback";
/// Extension of a session's exported history.
pub const HISTORY_EXTENSION: &str = "vt";
/// Prefix of the staging directory of an export or import below the data directory (hidden).
pub const STAGING_PREFIX: &str = ".transfer-";
/// Below the staging directory: the projects of an import, remapped and checked, for the daemon.
pub const READY_DIR: &str = "ready";
/// Name of the daemon's swap of project files (`ferrum_config::swap`).
pub const DATA_PART: &str = "data";

/// Most projects of one import. Anti-hostile cap: the protocol's lists hold as many (1 024), and
/// nobody has that many projects.
pub const MAX_IMPORT_PROJECTS: usize = 1_024;
/// Most sessions of one import. Anti-hostile cap: every session starts a shell; the reference
/// setup has 10 (`docs/03`), so 512 leaves room and stays below the usual process limits.
pub const MAX_IMPORT_SESSIONS: usize = 512;
/// Most directories one import asks to remap. Anti-hostile cap on the dialog's rows.
pub const MAX_IMPORT_ROOTS: usize = 1_024;
/// Most [`Concern`]s a [`Preview`] lists; the rest is counted. Anti-hostile cap on the dialog's
/// rows, as [`MAX_IMPORT_ROOTS`].
pub const MAX_CONCERNS: usize = 1_024;

/// The staging directory of transfer `id` below `data_dir`.
pub fn staging_dir(data_dir: &Path, id: u64) -> PathBuf {
    data_dir.join(format!("{STAGING_PREFIX}{id}"))
}

/// The file name of the exported history of session `key`.
pub fn history_file(key: u64) -> String {
    format!("{key}.{HISTORY_EXTENSION}")
}

/// The session a history file belongs to.
pub fn history_key(file: &Path) -> Option<u64> {
    let is_history = file.extension().is_some_and(|extension| extension == HISTORY_EXTENSION);
    is_history.then(|| file.file_stem()?.to_str()?.parse().ok()).flatten()
}

/// What an archive holds (`docs/09` §8: "choose contents").
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub enum Part {
    /// Settings and keybindings.
    Settings,
    /// User themes.
    Themes,
    /// Projects with their sessions and layouts.
    Projects,
    /// The sessions' history (`docs/10` §4: only when asked for). Goes with the projects.
    Scrollback,
}

/// What an import does with the data here.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ImportMode {
    /// Add what is missing here; what both have stays as it is here.
    Merge,
    /// Take the archive's version of everything it holds.
    Replace,
}

/// A directory of the archive and where it is on this computer.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RootMove {
    /// As the archive names it.
    pub from: String,
    /// The directory here.
    pub to: String,
}

/// What the helper process does. `id` names the staging directory.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum TransferJob {
    /// Write an archive.
    Export {
        /// The transfer.
        id: u64,
        /// The archive to create.
        path: PathBuf,
        /// Its contents.
        parts: Vec<Part>,
    },
    /// Unpack an archive into the staging directory and describe it. Nothing here changes.
    Open {
        /// The transfer.
        id: u64,
        /// The archive.
        path: PathBuf,
    },
    /// Import what `Open` unpacked.
    Import {
        /// The transfer.
        id: u64,
        /// Merge or replace.
        mode: ImportMode,
        /// Where the directories are here.
        roots: Vec<RootMove>,
    },
    /// Remove what a cancelled export or import left.
    Discard {
        /// The transfer.
        id: u64,
        /// The archive that was being written.
        path: Option<PathBuf>,
    },
}

/// A project of an archive.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PreviewProject {
    /// Its name.
    pub name: String,
    /// Its sessions, which start once imported.
    pub sessions: u32,
}

/// What an archive can bring that runs a program or weakens a protection (`docs/10` §1, §3).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub enum ConcernKind {
    /// A shell profile's program and arguments.
    Profile,
    /// A shell profile's environment.
    ProfileEnv,
    /// Where a shell profile starts: a command given as a relative path is found from there.
    ProfileDir,
    /// The profile of sessions that name none.
    DefaultProfile,
    /// The program that opens files.
    EditorCommand,
    /// No question before a paste of several lines that would run at once (`docs/10` §3.2).
    PasteConfirmation,
    /// Programs are not told what is pasted, so they take it as typed (`docs/10` §3.2).
    BracketedPaste,
    /// What programs may do with the clipboard (OSC 52).
    Osc52,
    /// The links that open.
    UrlSchemes,
    /// Where pasted images are saved.
    ClipsDir,
    /// Whether new versions are looked for: the fixes of vulnerabilities, or a use of the network
    /// (`docs/10` §4, §5).
    UpdateCheck,
    /// Which versions are.
    UpdateChannel,
    /// A command a project's startup recipe types.
    StartupCommand,
}

/// One such thing that an import would change here.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Concern {
    /// What it is.
    pub kind: ConcernKind,
    /// The profile, or the project and its session; empty for a setting there is one of.
    pub of: String,
    /// Its value, on one line and with no character that hides or reorders others.
    pub value: String,
    /// How many characters `of` and `value` lack: they are cut when they are long.
    pub cut: u32,
}

/// The [`Concern`]s of one way to import.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct Concerns {
    /// How many more there are than listed.
    pub more: u32,
    /// At most [`MAX_CONCERNS`] of them.
    pub listed: Vec<Concern>,
}

/// What an archive holds, for the user to decide.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct Preview {
    /// Its parts.
    pub parts: Vec<Part>,
    /// Number of themes.
    pub themes: u32,
    /// Its projects.
    pub projects: Vec<PreviewProject>,
    /// Project directories that do not exist on this computer.
    pub missing_roots: Vec<String>,
    /// What a merge brings that can run something or weaken a protection.
    pub merge: Concerns,
    /// The same for a replace.
    pub replace: Concerns,
}

/// Why a transfer did not happen. Every one but [`Self::Interrupted`] leaves the data here as it
/// was.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum TransferFailure {
    /// The archive cannot be read: missing, or no permission.
    Unreadable,
    /// Not a `.ferrum` archive, damaged, truncated or not allowed.
    BadArchive,
    /// Made by a newer Ferrum.
    TooNew,
    /// Over a size limit of the settings (`import_export`).
    TooLarge,
    /// More projects, sessions or directories than an import takes ([`MAX_IMPORT_PROJECTS`],
    /// [`MAX_IMPORT_SESSIONS`], [`MAX_IMPORT_ROOTS`]).
    TooMany,
    /// A project is over a limit of the settings (`projects.limits`).
    OverLimits,
    /// A file with the archive's name exists.
    Exists,
    /// The disk is full.
    DiskFull,
    /// A directory given for a project cannot be used (not absolute, or used twice).
    BadRoots,
    /// Another import or export runs.
    Busy,
    /// The daemon is too old for this (protocol 1.5).
    OldDaemon,
    /// The import could be neither finished nor undone: the next start or import does it. This one
    /// does not leave the data as it was.
    Interrupted,
    /// Undone, but something was changed meanwhile, and is kept apart (`changed-<id>-<part>`).
    Kept,
    /// The daemon or the helper went away; nothing is left to undo.
    Stopped,
    /// Anything else (a file could not be written).
    Failed,
}

/// What the helper process answers.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum TransferOutcome {
    /// The archive is written.
    Exported {
        /// Files in it.
        files: u32,
    },
    /// The archive is unpacked and usable.
    Opened(Preview),
    /// The import is done.
    Imported {
        /// What was imported.
        parts: Vec<Part>,
        /// Shortcuts left out of a merge: another action has their keys here.
        skipped_shortcuts: u32,
        /// The directories that keep what was replaced; none when nothing was.
        backups: Vec<PathBuf>,
    },
    /// It did not happen.
    Failed(TransferFailure),
    /// The leftovers are gone.
    Discarded,
}

/// Moves the directories of a project to this computer: its roots, the sessions' working
/// directories below them and the recipe's sub-directories. A working directory below no moved
/// root stays when this system can use it and is forgotten otherwise.
pub fn remap(parts: &mut ProjectParts, moves: &[RootMove]) {
    let foreign: Vec<bool> = parts.roots.iter().map(|root| is_windows(root)).collect();
    for root in &mut parts.roots {
        if let Some(moved) = moved(root, moves) {
            *root = moved;
        }
    }
    for session in &mut parts.sessions {
        session.cwd = session
            .cwd
            .take()
            .and_then(|cwd| moved(&cwd, moves).or_else(|| cwd.is_absolute().then_some(cwd)));
    }
    for session in parts.recipe.iter_mut().flat_map(|recipe| &mut recipe.sessions) {
        let from_windows = foreign.get(usize::from(session.root)).copied().unwrap_or_default();
        if let Some(subdir) = session.subdir.as_mut().filter(|_| from_windows) {
            *subdir = pieces(&subdir.to_string_lossy(), true).into_iter().collect();
        }
    }
}

/// The directories of `projects` that are not on this computer, each once, in order.
pub fn missing_roots<'a>(projects: impl IntoIterator<Item = &'a ProjectParts>) -> Vec<String> {
    let mut seen = BTreeSet::new();
    let roots = projects.into_iter().flat_map(|project| &project.roots);
    roots
        .filter(|root| !(root.is_absolute() && root.is_dir()))
        .filter(|root| seen.insert((*root).clone()))
        .map(|root| root.to_string_lossy().into_owned())
        .collect()
}

/// `path` in its new place: below the deepest moved directory that holds it.
fn moved(path: &Path, moves: &[RootMove]) -> Option<PathBuf> {
    let path = path.to_str()?;
    let windows = is_windows(Path::new(path));
    let parts = pieces(path, windows);
    if parts.contains(&"..") {
        return None;
    }
    let same = |a: &str, b: &str| if windows { a.eq_ignore_ascii_case(b) } else { a == b };
    let holding = moves.iter().filter_map(|to| {
        let from = pieces(&to.from, windows);
        let holds = is_windows(Path::new(&to.from)) == windows
            && from.len() <= parts.len()
            && from.iter().zip(&parts).all(|(a, b)| same(a, b));
        holds.then_some((from.len(), &to.to))
    });
    let (depth, to) = holding.max_by_key(|(depth, _)| *depth)?;
    let mut place = PathBuf::from(to);
    place.extend(parts.iter().skip(depth));
    Some(place)
}

/// The names of a path; Windows takes both separators (`C:/Users` comes from OSC 7).
fn pieces(path: &str, windows: bool) -> Vec<&str> {
    let is_separator = |ch: char| ch == '/' || (windows && ch == '\\');
    path.split(is_separator).filter(|name| !name.is_empty() && *name != ".").collect()
}

/// Whether `path` was written on Windows: a drive or a network share.
fn is_windows(path: &Path) -> bool {
    let text = path.to_string_lossy();
    match text.as_bytes() {
        [drive, b':', b'\\' | b'/', ..] => drive.is_ascii_alphabetic(),
        [b'\\', b'\\', ..] => true,
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Project, Recipe, RecipeSession, SessionEntry, SessionKey};

    /// The parts of a project another system wrote (its paths are not absolute here).
    fn foreign(roots: &[&str], cwds: &[&str]) -> ProjectParts {
        let here = std::env::temp_dir();
        let project = Project::new(crate::ProjectId::new_random(), vec![here]).unwrap();
        let mut parts = project.into_parts();
        parts.roots = roots.iter().map(PathBuf::from).collect();
        for (key, cwd) in (1..).zip(cwds) {
            let mut entry = SessionEntry::new(SessionKey(key), 0);
            entry.cwd = Some(PathBuf::from(cwd));
            parts.sessions.push(entry);
        }
        parts
    }

    fn to(from: &str, dir: &Path) -> RootMove {
        RootMove { from: from.into(), to: dir.to_str().unwrap().into() }
    }

    fn cwds(parts: &ProjectParts) -> Vec<Option<PathBuf>> {
        parts.sessions.iter().map(|session| session.cwd.clone()).collect()
    }

    #[test]
    fn windows_paths_move_with_their_sessions_and_recipe() {
        let here = std::env::temp_dir();
        let cwds_in =
            [r"C:\work\api\src", "c:/Work/api/a b", r"C:\work\apiary", r"C:\work\api\..\x"];
        let mut parts = foreign(&[r"C:\work\api"], &cwds_in);
        let mut session = RecipeSession::new("web", 0);
        session.subdir = Some(PathBuf::from(r"front\web"));
        parts.recipe = Some(Recipe::new(vec![session], crate::Arrangement::Single));
        remap(&mut parts, &[to(r"C:\work\api", &here)]);
        assert_eq!(parts.roots, std::slice::from_ref(&here));
        let mut expected = vec![Some(here.join("src")), Some(here.join("a b"))];
        // A sibling, or a path that climbs out, is not below the root.
        expected.extend(if cfg!(windows) {
            [Some(cwds_in[2].into()), Some(cwds_in[3].into())]
        } else {
            [None, None]
        });
        assert_eq!(cwds(&parts), expected);
        let subdir = parts.recipe.as_ref().unwrap().sessions[0].subdir.clone().unwrap();
        assert_eq!(subdir, Path::new("front").join("web"));
        assert!(Project::try_from(parts).is_ok());
    }

    #[test]
    fn unix_paths_move_to_the_deepest_moved_directory() {
        let (outer, inner) = (std::env::temp_dir().join("o"), std::env::temp_dir().join("i"));
        let mut parts = foreign(&["/w", "/w/in"], &["/w/a", "/w/in/b", "/W/a"]);
        remap(&mut parts, &[to("/w", &outer), to("/w/in", &inner)]);
        assert_eq!(parts.roots, [outer.clone(), inner.clone()]);
        let other = cfg!(unix).then(|| PathBuf::from("/W/a")); // letter case counts on Unix
        assert_eq!(cwds(&parts), [Some(outer.join("a")), Some(inner.join("b")), other]);
    }

    #[test]
    fn only_directories_that_are_not_here_are_missing() {
        let here = std::env::temp_dir();
        let gone = here.join("ferrum-no-such-directory");
        let (here, gone) = (here.to_str().unwrap(), gone.to_str().unwrap());
        let foreign_root = if cfg!(windows) { "/home/a" } else { r"C:\a" };
        let projects = [foreign(&[here, gone], &[]), foreign(&[gone, foreign_root], &[])];
        assert_eq!(missing_roots(&projects), [gone, foreign_root]);
    }

    #[test]
    fn history_files_name_their_session() {
        assert_eq!(history_key(Path::new(&history_file(12))), Some(12));
        for name in ["12.txt", "x.vt", "vt", "-1.vt"] {
            assert_eq!(history_key(Path::new(name)), None, "{name}");
        }
    }
}
