//! How this Ferrum was installed, which decides who updates it (`FR-DIST-002`: "package-manager
//! installs defer to the package manager").
//!
//! The packages Ferrum updates itself carry the file [`MARKER`] with their name (`cargo xtask
//! dist` writes it). Every other one has none and is left alone: `.deb`, `.rpm`, `.msi`, the
//! AUR package, Scoop and winget (whose files belong to a package manager) and a build from
//! source. A Homebrew cask installs the same application as the `.dmg`, so it is recognized by
//! Homebrew's own record of it.

use std::path::{Path, PathBuf};

/// The file that names the package.
const MARKER: &str = "ferrum-package";
/// Where Homebrew records the cask, on Apple silicon and Intel.
const CASKS: [&str; 2] = ["/opt/homebrew/Caskroom/ferrum", "/usr/local/Caskroom/ferrum"];
/// The variables in which the `AppImage` runtime gives the file it runs and the folder where it
/// opened it. Programs started from another image inherit that one's.
const APPIMAGE_VAR: &str = "APPIMAGE";
const APPDIR_VAR: &str = "APPDIR";
/// The one file of an `AppImage` update.
const APPIMAGE_FILE: &str = "Ferrum.AppImage";
/// Where the programs are in an application of macOS.
const APP_PROGRAMS: &str = "Contents/MacOS";

/// A package Ferrum updates itself.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Package {
    /// The `.tar.gz` of Linux: a folder.
    TarGz,
    /// The `.AppImage` of Linux: one file.
    AppImage,
    /// The `.dmg` of macOS: `Ferrum.app`.
    Dmg,
    /// The portable `.zip` of Windows: a folder.
    Zip,
}

impl Package {
    const ALL: [Self; 4] = [Self::TarGz, Self::AppImage, Self::Dmg, Self::Zip];

    /// Its name, in the marker file and in the manifest.
    pub fn name(self) -> &'static str {
        match self {
            Self::TarGz => "tar.gz",
            Self::AppImage => "appimage",
            Self::Dmg => "dmg",
            Self::Zip => "zip",
        }
    }

    /// The package called `name`.
    pub(super) fn named(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|package| package.name() == name)
    }
}

/// The file of this program; the others are beside it. Links are followed (Homebrew makes one),
/// which macOS does not do by itself. A Windows path stays as it is: the resolved form confuses
/// other programs.
pub fn own_program() -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?;
    if cfg!(unix) { exe.canonicalize().ok() } else { Some(exe) }
}

/// A Ferrum that updates itself.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Installation {
    /// Its package.
    pub package: Package,
    /// The folder of its files, or the file of an `AppImage`.
    pub root: PathBuf,
}

impl Installation {
    /// The installation this program belongs to; `None` when something else updates it.
    pub fn find() -> Option<Self> {
        let exe = own_program()?;
        let path = |name| std::env::var_os(name).map(PathBuf::from);
        let image = path(APPIMAGE_VAR).zip(path(APPDIR_VAR));
        let image = image.as_ref().map(|(image, dir)| (image.as_path(), dir.as_path()));
        Self::of(&exe, image, &CASKS.map(Path::new))
    }

    /// The installation of the program `exe`, with the `AppImage` the variables name and the folder
    /// it is open in, and Homebrew's records at `casks`.
    fn of(exe: &Path, image: Option<(&Path, &Path)>, casks: &[&Path]) -> Option<Self> {
        let programs = exe.parent()?;
        let read = |dir: &Path| std::fs::read_to_string(dir.join(MARKER)).ok();
        let resources = programs.parent().map(|contents| contents.join("Resources"));
        let marker = read(programs).or_else(|| read(&resources?))?;
        let package = Package::named(marker.trim())?;
        let root = match package {
            Package::TarGz | Package::Zip => programs.to_path_buf(),
            Package::AppImage => {
                let (image, dir) = image.filter(|(image, _)| image.is_file())?;
                let is_ours = exe.starts_with(dir.canonicalize().ok()?);
                is_ours.then(|| image.canonicalize().ok())??
            }
            Package::Dmg if casks.iter().any(|cask| cask.exists()) => return None,
            Package::Dmg => programs
                .ends_with(APP_PROGRAMS)
                .then(|| programs.ancestors().nth(2))??
                .to_path_buf(),
        };
        Some(Self { package, root })
    }

    /// The program `name` (without its extension) among the files of an update.
    pub(super) fn entry(&self, name: &str) -> PathBuf {
        let file = format!("{name}{}", std::env::consts::EXE_SUFFIX);
        match self.package {
            Package::TarGz | Package::Zip => file.into(),
            Package::AppImage => APPIMAGE_FILE.into(),
            Package::Dmg => Path::new(APP_PROGRAMS).join(file),
        }
    }

    /// Where the file `entry` of an update goes.
    pub(super) fn target(&self, entry: &Path) -> PathBuf {
        match self.package {
            Package::AppImage => self.root.clone(),
            _ => self.root.join(entry),
        }
    }

    /// The program that starts this Ferrum.
    pub fn program(&self) -> PathBuf {
        self.target(&self.entry("ferrum"))
    }

    /// Whether this user can replace its files: not in a disk image that was opened and not
    /// copied, nor in a folder of the administrator.
    pub(super) fn is_writable(&self) -> bool {
        let program = self.program();
        let Some(dir) = program.parent() else { return false };
        let probe = dir.join(format!(".ferrum-write-{}", std::process::id()));
        let is_written = std::fs::write(&probe, b"").is_ok();
        // Best effort: an empty hidden file stays when it cannot be removed.
        let _removed = std::fs::remove_file(&probe);
        is_written
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ferrum_testkit::temp::TempDir;

    fn marked(dir: &Path, name: &str) {
        std::fs::create_dir_all(dir).unwrap();
        std::fs::write(dir.join(MARKER), format!("{name}\n")).unwrap();
    }

    #[test]
    fn only_marked_packages_update_themselves() {
        let dir = TempDir::new("install").unwrap();
        let exe = dir.join("ferrum");
        assert_eq!(Installation::of(&exe, None, &[]), None, "a package manager's, or a build");
        marked(&dir.join(""), "deb");
        assert_eq!(Installation::of(&exe, None, &[]), None, "not one of ours");
        marked(&dir.join(""), "zip");
        let found = Installation::of(&exe, None, &[]).unwrap();
        assert_eq!((found.package, found.root.as_path()), (Package::Zip, exe.parent().unwrap()));
        assert!(found.is_writable());
        assert!(found.program().ends_with(format!("ferrum{}", std::env::consts::EXE_SUFFIX)));
    }

    #[test]
    fn a_homebrew_cask_is_left_to_homebrew() {
        let dir = TempDir::new("cask").unwrap();
        let app = dir.join("Ferrum.app");
        marked(&app.join("Contents").join("Resources"), "dmg");
        let exe = app.join("Contents").join("MacOS").join("ferrum");
        let cask = dir.join("Caskroom");
        let found = Installation::of(&exe, None, &[&cask]).unwrap();
        assert_eq!((found.package, &found.root), (Package::Dmg, &app));
        assert_eq!(
            found.program(),
            app.join("Contents/MacOS").join(format!("ferrum{}", std::env::consts::EXE_SUFFIX))
        );
        std::fs::create_dir(&cask).unwrap();
        assert_eq!(Installation::of(&exe, None, &[&cask]), None);
    }

    #[test]
    fn an_appimage_is_the_file_its_runtime_names() {
        let dir = TempDir::new("appimage").unwrap();
        marked(&dir.join("mount"), "appimage");
        let mount = dir.join("mount").canonicalize().unwrap();
        let (exe, image) = (mount.join("ferrum"), dir.join("F.AppImage"));
        let ours = Some((image.as_path(), mount.as_path()));
        assert_eq!(Installation::of(&exe, None, &[]), None, "unpacked by hand");
        assert_eq!(Installation::of(&exe, ours, &[]), None, "no such file");
        std::fs::write(&image, b"x").unwrap();
        let other = dir.join("other");
        std::fs::create_dir(&other).unwrap();
        let inherited = Some((image.as_path(), other.as_path()));
        assert_eq!(Installation::of(&exe, inherited, &[]), None, "another program's image");
        let found = Installation::of(&exe, ours, &[]).unwrap();
        assert_eq!(found.program(), image.canonicalize().unwrap());
        assert_eq!(found.target(Path::new(APPIMAGE_FILE)), found.program());
    }
}
