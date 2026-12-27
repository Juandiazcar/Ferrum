//! The packages of Linux (`docs/11` §2), all from one tree: `.deb` and `.rpm` with the metadata of
//! `crates/ferrum-app/Cargo.toml`, a `.tar.gz` for any folder, and an `AppImage`.

use std::io::Write as _;
use std::path::Path;

use anyhow::{Context, Result, ensure};

use super::archive::tar_gz;
use super::{Build, MARKER, PROGRAMS, WORK, arg, copy, icon, must, put_legal, write};

/// The tree the metadata of `.deb` and `.rpm` names.
const SHARE: &str = "dist/work/share";
/// The newest glibc the programs may need, 2.x (`docs/11` §2).
const GLIBC_MINOR: u32 = 31;

pub(super) fn pack(build: &Build) -> Result<()> {
    for program in PROGRAMS {
        let minor = glibc_minor(&std::fs::read(build.programs.join(program))?);
        ensure!(minor <= GLIBC_MINOR, "{program} needs glibc 2.{minor}: build it on an older one");
    }
    put_share(build)?;
    pack_tar_gz(build)?;
    let (deb, rpm) = (build.package("deb"), build.package("rpm"));
    must(&[
        "cargo",
        "deb",
        "--no-build",
        "--no-strip",
        "--target",
        &build.target,
        "-p",
        "ferrum-app",
        "--output",
        arg(&deb)?,
    ])?;
    must(&[
        "cargo",
        "generate-rpm",
        "--target",
        &build.target,
        "-p",
        "crates/ferrum-app",
        "--set-metadata",
        &format!("version = \"{}\"", rpm_version(&build.version)),
        "--output",
        arg(&rpm)?,
    ])?;
    pack_appimage(build)
}

/// An RPM version has no hyphen, and `~` puts a pre-release before its release.
fn rpm_version(version: &str) -> String {
    version.replace('-', "~")
}

/// What a software center calls this version: one that is not finished is not offered as if it were.
fn release_type(version: &str) -> &'static str {
    if version.contains('-') { "development" } else { "stable" }
}

/// What goes to `/usr/share`.
fn put_share(build: &Build) -> Result<()> {
    let share = Path::new(SHARE);
    copy(Path::new(DESKTOP), &share.join("applications/ferrum.desktop"))?;
    let info = std::fs::read_to_string("packaging/linux/ferrum.metainfo.xml")?;
    let info = info.replace("{{version}}", &build.version).replace("{{date}}", &date()?);
    let info = info.replace("{{type}}", release_type(&build.version));
    write(&share.join("metainfo/io.github.juandiazcar.ferrum.metainfo.xml"), &info)?;
    let icons = share.join("icons/hicolor");
    for size in icon::SIZES.into_iter().filter(|size| *size <= 512) {
        let to = icons.join(format!("{size}x{size}/apps/ferrum.png"));
        copy(Path::new(&icon::png(size)), &to)?;
    }
    copy(Path::new("assets/brand/ferrum-icon.svg"), &icons.join("scalable/apps/ferrum.svg"))?;
    put_legal(build, &share.join("doc/ferrum"))?;
    let terminfo = share.join("terminfo");
    std::fs::create_dir_all(&terminfo)?;
    must(&["tic", "-x", "-o", arg(&terminfo)?, "assets/terminfo/xterm-ferrum.terminfo"])
}

const DESKTOP: &str = "packaging/linux/ferrum.desktop";

/// The day of the commit.
fn date() -> Result<String> {
    let date = crate::tools::capture(&["git", "log", "-1", "--format=%cs"])?;
    Ok(date.trim().to_owned())
}

fn pack_tar_gz(build: &Build) -> Result<()> {
    let dir = Path::new(WORK).join(build.name());
    build.put_programs(&dir)?;
    copy_tree(Path::new(SHARE), &dir.join("share"))?;
    write(&dir.join(MARKER), "tar.gz\n")?;
    tar_gz(&dir, &build.package("tar.gz"))
}

/// An `AppImage` is its runtime followed by a squashfs of the folder: `mksquashfs` and the runtime
/// that `FERRUM_APPIMAGE_RUNTIME` names (`release.yml` checks its hash) are all it takes.
fn pack_appimage(build: &Build) -> Result<()> {
    let runtime = std::env::var("FERRUM_APPIMAGE_RUNTIME")
        .context("FERRUM_APPIMAGE_RUNTIME names no runtime (packaging/linux/README.md)")?;
    let dir = Path::new(WORK).join("AppDir");
    build.put_programs(&dir.join("usr/bin"))?;
    write(&dir.join("usr/bin").join(MARKER), "appimage\n")?;
    copy_tree(Path::new(SHARE), &dir.join("usr/share"))?;
    copy(Path::new("packaging/linux/AppRun"), &dir.join("AppRun"))?;
    copy(Path::new(DESKTOP), &dir.join("ferrum.desktop"))?;
    copy(Path::new(&icon::png(256)), &dir.join("ferrum.png"))?;
    copy(Path::new(&icon::png(256)), &dir.join(".DirIcon"))?;
    let squashfs = Path::new(WORK).join("squashfs");
    must(&[
        "mksquashfs",
        arg(&dir)?,
        arg(&squashfs)?,
        "-root-owned",
        "-noappend",
        "-comp",
        "zstd",
        "-quiet",
        "-no-progress",
    ])?;
    let folder = Path::new(WORK).join(format!("{}-appimage", build.name()));
    let image = folder.join("Ferrum.AppImage");
    copy(Path::new(&runtime), &image)?;
    let mut file = std::fs::File::options().append(true).open(&image)?;
    file.write_all(&std::fs::read(&squashfs)?)?;
    drop(file);
    must(&["chmod", "755", arg(&image)?])?;
    copy(&image, &build.package("AppImage"))?;
    tar_gz(&folder, &build.package("appimage.update.tar.gz"))
}

fn copy_tree(from: &Path, to: &Path) -> Result<()> {
    for entry in std::fs::read_dir(from)? {
        let entry = entry?;
        let to = to.join(entry.file_name());
        if entry.path().is_dir() {
            copy_tree(&entry.path(), &to)?;
        } else {
            copy(&entry.path(), &to)?;
        }
    }
    Ok(())
}

/// The minor version of the newest glibc symbol `program` names (`GLIBC_2.31`).
fn glibc_minor(program: &[u8]) -> u32 {
    const NAME: &[u8] = b"GLIBC_2.";
    let named = program.windows(NAME.len()).enumerate().filter(|(_, bytes)| *bytes == NAME);
    let minors = named.map(|(at, _)| {
        let digits = program.iter().skip(at + NAME.len()).take_while(|byte| byte.is_ascii_digit());
        digits.take(4).fold(0, |minor, digit| minor * 10 + u32::from(digit - b'0'))
    });
    minors.max().unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_newest_glibc_symbol_counts() {
        assert_eq!(glibc_minor(b"\0GLIBC_2.17\0GLIBC_2.31\0GLIBC_2.2.5\0GLIBC_PRIVATE\0"), 31);
        assert_eq!(glibc_minor(b"GLIBC_2."), 0);
    }

    #[test]
    fn a_pre_release_is_older_than_its_release_and_says_so() {
        assert_eq!(rpm_version("1.0.0-rc.1"), "1.0.0~rc.1");
        assert_eq!(rpm_version("1.0.0"), "1.0.0");
        assert_eq!(release_type("1.0.0-rc.1"), "development");
        assert_eq!(release_type("1.0.0"), "stable");
    }
}
