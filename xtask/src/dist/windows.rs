//! The packages of Windows (`docs/11` §4): the installer, made by `WiX`, and the portable `.zip`.
//! They are unsigned unless `FERRUM_SIGN_THUMBPRINT` names a certificate of this computer's store
//! (`docs/release/signing.md`).

use std::path::Path;

use anyhow::Result;

use super::{Build, MARKER, PROGRAMS, WORK, arg, icon, must, put_legal, write};

pub(super) fn pack(build: &Build) -> Result<()> {
    let dir = Path::new(WORK).join(build.name());
    build.put_programs(&dir)?;
    for program in PROGRAMS {
        sign(&dir.join(build.file_of(program)))?;
    }
    put_legal(build, &dir)?;
    pack_msi(build, &dir)?;
    // Only the portable copy updates itself; the installer's belongs to Windows Installer.
    write(&dir.join(MARKER), "zip\n")?;
    super::archive::tar_gz(&dir, &build.package("update.tar.gz"))?;
    // The `tar` of Windows writes `.zip` files.
    let zip = build.package("zip");
    let name = build.name();
    must(&[r"C:\Windows\System32\tar.exe", "-a", "-c", "-f", arg(&zip)?, "-C", WORK, &name])
}

fn pack_msi(build: &Build, dir: &Path) -> Result<()> {
    let icon = Path::new(WORK).join("ferrum.ico");
    icon::ico(&icon)?;
    let msi = build.package("msi");
    let version = format!("Version={}", msi_version(&build.version));
    let (dir, icon) = (format!("Dir={}", arg(dir)?), format!("Icon={}", arg(&icon)?));
    must(&[
        "wix",
        "build",
        "packaging/windows/ferrum.wxs",
        "-arch",
        if build.arch == "aarch64" { "arm64" } else { "x64" },
        "-ext",
        "WixToolset.UI.wixext",
        "-d",
        &version,
        "-d",
        &dir,
        "-d",
        &icon,
        "-pdbtype",
        "none",
        "-o",
        arg(&msi)?,
    ])?;
    sign(&msi)
}

/// Windows Installer only knows numbers.
fn msi_version(version: &str) -> &str {
    version.split('-').next().unwrap_or(version)
}

fn sign(path: &Path) -> Result<()> {
    let Ok(thumbprint) = std::env::var("FERRUM_SIGN_THUMBPRINT") else { return Ok(()) };
    must(&[
        "signtool",
        "sign",
        "/sha1",
        &thumbprint,
        "/fd",
        "sha256",
        "/tr",
        "http://timestamp.digicert.com",
        "/td",
        "sha256",
        arg(path)?,
    ])
}

#[cfg(test)]
mod tests {
    use super::super::CRATE_LICENSES;
    use super::*;

    /// The installer lists its files one by one.
    #[test]
    fn the_installer_has_every_file_of_the_folder() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap();
        let text = std::fs::read_to_string(root.join("packaging/windows/ferrum.wxs")).unwrap();
        let legal = super::super::LEGAL.map(|file| file.rsplit('/').next().unwrap().to_owned());
        let programs = PROGRAMS.map(|program| format!("{program}.exe"));
        let names = legal.into_iter().chain(programs).chain([CRATE_LICENSES.to_owned()]);
        for name in names {
            assert!(text.contains(&format!("$(Dir)\\{name}\"")), "{name}");
        }
    }

    #[test]
    fn windows_installer_gets_numbers() {
        assert_eq!(msi_version("1.2.3-rc.1"), "1.2.3");
    }
}
