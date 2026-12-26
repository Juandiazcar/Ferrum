//! The picker helper (ADR 0025 decision 3, `docs/14` Q-06): `ferrum --pick-folder <token>`,
//! `--pick-archive`, `--pick-theme` or `--pick-shortcuts`, started by the UI's IPC thread, opens
//! the native dialog (`rfd`), prints the chosen folders or file (none when cancelled) and exits,
//! so the dialog's libraries never stay resident in the UI process. The paths are printed as the
//! OS holds them, never converted: on Unix their bytes, on Windows their UTF-16 units
//! (little-endian), each path followed by a zero unit. `--list-installed` finds the fonts and
//! shells of this computer the same way: reading every font and asking WSL takes long.

use std::io::Write as _;
use std::path::PathBuf;

use anyhow::Context as _;
use ferrum_app::update::Answer;
use ferrum_config::archive::ARCHIVE_EXTENSION;
use ferrum_config::{Channel, THEME_EXTENSIONS};
use ferrum_project::transfer::{TransferJob, TransferOutcome};
use ferrum_ui::edit::settings::Installed;

/// What the native dialog calls the files it shows.
const THEMES: &str = "Themes";
const SHORTCUTS: &str = "Shortcuts";

/// What a helper process does; each is an option of `ferrum`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Task {
    /// Choose folders.
    Folders,
    /// Choose a `.ferrum` archive.
    Archive,
    /// Choose a theme file of a format Ferrum imports.
    Theme,
    /// Choose a file of shortcuts.
    Keys,
    /// Export or import (`transfer.rs`).
    Transfer(TransferJob),
    /// Remove what a transfer left (`TransferJob::Discard`), once the helpers `ends` of the same
    /// window are ended. It is never refused: it waits for the helper of another window.
    Discard {
        /// The job.
        job: TransferJob,
        /// The tokens of the window's helpers.
        ends: Vec<u64>,
    },
    /// Find the fonts and shells of this computer (`installed.rs`).
    Installed,
    /// Look for an update (`ferrum-update`, ADR 0030).
    Update(Check),
}

/// A check for updates.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Check {
    /// Which versions are offered.
    pub(crate) channel: Channel,
    /// The state directory.
    pub(crate) state: PathBuf,
}

/// Which native dialog opens.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Dialog {
    Folders,
    Archive,
    Theme,
    Keys,
}

/// What the helper answered.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Picked {
    /// The chosen folders or file; none when the dialog was cancelled.
    Paths(Vec<PathBuf>),
    /// How the export or import went.
    Transferred(TransferOutcome),
    /// The fonts and shells found.
    Installed(Installed),
    /// What a check for updates found.
    Update(Answer),
    /// The updater could not start.
    NoUpdater,
    /// No answer: the helper could not start, failed, or was ended.
    Failed,
}

/// Runs the helper.
///
/// # Errors
/// The output could not be written.
pub(crate) fn run(dialog: Dialog) -> anyhow::Result<()> {
    let native = rfd::FileDialog::new();
    let picked = match dialog {
        Dialog::Folders => native.pick_folders().unwrap_or_default(),
        Dialog::Archive => file(native, (ARCHIVE_EXTENSION, &[ARCHIVE_EXTENSION])),
        Dialog::Theme => file(native, (THEMES, &THEME_EXTENSIONS)),
        Dialog::Keys => file(native, (SHORTCUTS, &["toml"])),
    };
    let mut out = std::io::stdout().lock();
    out.write_all(&encode(&picked)).context("the paths could not be printed")?;
    out.flush().context("the paths could not be printed")
}

/// The file chosen among those called `name` with one of `extensions`.
fn file(native: rfd::FileDialog, (name, extensions): (&str, &[&str])) -> Vec<PathBuf> {
    native.add_filter(name, extensions).pick_file().into_iter().collect()
}

/// `paths`, each followed by a zero unit (a path never holds one).
#[cfg(unix)]
pub(crate) fn encode(paths: &[PathBuf]) -> Vec<u8> {
    use std::os::unix::ffi::OsStrExt as _;
    let mut bytes = Vec::new();
    for path in paths {
        bytes.extend_from_slice(path.as_os_str().as_bytes());
        bytes.push(0);
    }
    bytes
}

/// The paths of [`encode`]'s output (a last path without its zero is kept too).
#[cfg(unix)]
pub(crate) fn decode(bytes: &[u8]) -> Vec<PathBuf> {
    use std::os::unix::ffi::OsStrExt as _;
    bytes
        .split(|&byte| byte == 0)
        .filter(|path| !path.is_empty())
        .map(|path| PathBuf::from(std::ffi::OsStr::from_bytes(path)))
        .collect()
}

/// `paths` as UTF-16 units, little-endian, each followed by a zero unit.
#[cfg(windows)]
pub(crate) fn encode(paths: &[PathBuf]) -> Vec<u8> {
    use std::os::windows::ffi::OsStrExt as _;
    let units = paths.iter().flat_map(|path| path.as_os_str().encode_wide().chain([0]));
    units.flat_map(u16::to_le_bytes).collect()
}

/// The paths of [`encode`]'s output.
#[cfg(windows)]
pub(crate) fn decode(bytes: &[u8]) -> Vec<PathBuf> {
    use std::os::windows::ffi::OsStringExt as _;
    let units: Vec<u16> =
        bytes.as_chunks::<2>().0.iter().map(|&pair| u16::from_le_bytes(pair)).collect();
    units
        .split(|&unit| unit == 0)
        .filter(|path| !path.is_empty())
        .map(|path| PathBuf::from(std::ffi::OsString::from_wide(path)))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn paths_round_trip_unchanged() {
        let paths = vec![PathBuf::from("/w/front"), PathBuf::from("/w/back side/ü")];
        assert_eq!(decode(&encode(&paths)), paths);
        assert_eq!(decode(&[]), Vec::<PathBuf>::new(), "cancelled");
    }

    #[cfg(unix)]
    #[test]
    fn a_path_that_is_not_utf8_round_trips_unchanged() {
        use std::os::unix::ffi::OsStrExt as _;
        let path = PathBuf::from(std::ffi::OsStr::from_bytes(b"/w/\xff\xfe"));
        assert_eq!(decode(&encode(std::slice::from_ref(&path))), [path]);
    }
}
