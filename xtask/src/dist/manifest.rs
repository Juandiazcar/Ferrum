//! `cargo xtask dist manifest`: with the packages of every platform in `dist/`, writes what goes
//! with them: the source code, the manifest of the updater (`update.toml`, which `release.yml`
//! signs), the manifests of the package managers (`FR-DIST-003`), also packed, and `SHA256SUMS` of
//! every file of the release.

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::path::Path;

use anyhow::{Context, Result, ensure};
use sha2::{Digest as _, Sha256};

use super::archive::tar_gz;
use super::{DIST, arg, must, packages, workspace, write};
use crate::out;

/// The systems, the package of each one that updates itself, and the end of what it downloads.
const UPDATES: [(&str, &str, &str); 4] = [
    ("linux", "tar.gz", "tar.gz"),
    ("linux", "appimage", "appimage.update.tar.gz"),
    ("macos", "dmg", "update.tar.gz"),
    ("windows", "zip", "update.tar.gz"),
];
/// The other packages of a release.
const PACKAGES: [(&str, &str); 6] = [
    ("linux", "deb"),
    ("linux", "rpm"),
    ("linux", "AppImage"),
    ("macos", "dmg"),
    ("windows", "msi"),
    ("windows", "zip"),
];
const ARCHES: [&str; 2] = ["x86_64", "aarch64"];
/// The manifests of the package managers and their names in `dist/manifests/`.
const TEMPLATES: [(&str, &str); 6] = [
    ("packaging/homebrew/ferrum.rb", "homebrew/ferrum.rb"),
    ("packaging/windows/scoop/ferrum.json", "scoop/ferrum.json"),
    ("packaging/windows/winget/version.yaml", "winget/Ferrum.Ferrum.yaml"),
    ("packaging/windows/winget/installer.yaml", "winget/Ferrum.Ferrum.installer.yaml"),
    ("packaging/windows/winget/locale.yaml", "winget/Ferrum.Ferrum.locale.en-US.yaml"),
    ("packaging/arch/PKGBUILD", "arch/PKGBUILD"),
];

/// What the updater reads (`ferrum_app::update`).
const UPDATE: &str = "update.toml";

/// Which packages must be there.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Platforms {
    /// All of a release.
    All,
    /// Those there are, to try things on one computer.
    Some,
}

/// The size and SHA-256 of each file, by its name.
type Files = BTreeMap<String, (u64, String)>;

pub(crate) fn run(platforms: Platforms) -> Result<bool> {
    super::enter_root()?;
    let (version, _) = workspace()?;
    let source = Path::new(DIST).join(format!("ferrum-{version}-source.tar.gz"));
    let prefix = format!("--prefix=ferrum-{version}/");
    must(&["git", "archive", &prefix, "-o", arg(&source)?, "HEAD"])?;
    let files = read(&version)?;
    let missing = missing(&files, &version);
    ensure!(
        missing.is_empty() || platforms == Platforms::Some,
        "not in dist/: {}",
        missing.join(", ")
    );
    write(&Path::new(DIST).join(UPDATE), &update(&files, &version)?)?;
    for (template, name) in TEMPLATES {
        let filled = fill(&std::fs::read_to_string(template)?, &files, &version);
        match filled {
            Ok(text) => write(&Path::new(DIST).join("manifests").join(name), &text)?,
            Err(error) if platforms == Platforms::Some => out::info(&format!("{name}: {error}")),
            Err(error) => return Err(error),
        }
    }
    let managers = Path::new(DIST).join(format!("ferrum-{version}-package-managers.tar.gz"));
    tar_gz(&Path::new(DIST).join("manifests"), &managers)?;
    // Last, and read again: every file of the release is there now.
    write(&Path::new(DIST).join("SHA256SUMS"), &sums(&read(&version)?)?)?;
    super::report()
}

/// `SHA256SUMS`: the packages and `update.toml`.
fn sums(files: &Files) -> Result<String> {
    let mut sums = String::new();
    for (name, (_, sha256)) in files {
        writeln!(sums, "{sha256}  {name}")?;
    }
    writeln!(sums, "{}  {UPDATE}", describe(&Path::new(DIST).join(UPDATE))?.1)?;
    Ok(sums)
}

/// The size and SHA-256 of a file.
fn describe(path: &Path) -> Result<(u64, String)> {
    let bytes = std::fs::read(path)?;
    let mut sha256 = String::new();
    for byte in Sha256::digest(&bytes) {
        write!(sha256, "{byte:02x}")?;
    }
    Ok((u64::try_from(bytes.len())?, sha256))
}

/// The packages of `version` in `dist/`; those of another version are an error, not a release.
fn read(version: &str) -> Result<Files> {
    let mut files = Files::new();
    for path in packages()? {
        let name = arg(Path::new(path.file_name().context("no name")?))?.to_owned();
        if !name.starts_with("ferrum-") {
            continue; // what this step writes itself
        }
        ensure!(name.starts_with(&format!("ferrum-{version}-")), "{name} is not of {version}");
        files.insert(name, describe(&path)?);
    }
    Ok(files)
}

fn missing(files: &Files, version: &str) -> Vec<String> {
    let updates = UPDATES.map(|(os, _, end)| (os, end));
    let all = PACKAGES.into_iter().chain(updates);
    let names =
        all.flat_map(|(os, end)| ARCHES.map(|a| format!("ferrum-{version}-{os}-{a}.{end}")));
    names.filter(|name| !files.contains_key(name)).collect()
}

/// `update.toml` (`ferrum_app::update` reads it).
fn update(files: &Files, version: &str) -> Result<String> {
    let mut text = format!("schema_version = 1\nversion = \"{version}\"\n");
    for (os, package, end) in UPDATES {
        for arch in ARCHES {
            let name = format!("ferrum-{version}-{os}-{arch}.{end}");
            if let Some((size, sha256)) = files.get(&name) {
                write!(
                    text,
                    "\n[[files]]\nplatform = \"{os}-{arch}\"\npackage = \"{package}\"\n\
                     name = \"{name}\"\nsize = {size}\nsha256 = \"{sha256}\"\n"
                )?;
            }
        }
    }
    Ok(text)
}

/// Fills a template: `{{version}}`, and `{{sha256 END}}` with the hash of `ferrum-VERSION-END`.
fn fill(template: &str, files: &Files, version: &str) -> Result<String> {
    // Arch Linux allows no hyphen in a version. `1.0.0rc.1` is older than `1.0.0` there, and
    // `1.0.0_rc.1` would be newer.
    let text = template.replace("{{pkgver}}", &version.replace('-', ""));
    let text = text.replace("{{version}}", version);
    let mut parts = text.split("{{sha256 ");
    let mut filled = parts.next().unwrap_or_default().to_owned();
    for part in parts {
        let (end, rest) = part.split_once("}}").context("a sha256 that does not end")?;
        let name = format!("ferrum-{version}-{end}");
        let (_, sha256) = files.get(&name).with_context(|| format!("no {name}"))?;
        filled.push_str(sha256);
        filled.push_str(rest);
    }
    ensure!(!filled.contains("{{"), "something is not filled in");
    Ok(filled)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn files(names: &[String]) -> Files {
        names.iter().map(|name| (name.clone(), (7, "ab".repeat(32)))).collect()
    }

    #[test]
    fn a_release_has_every_package() {
        let names = missing(&Files::new(), "1.0.0");
        assert_eq!(names.len(), 20);
        assert_eq!(missing(&files(&names), "1.0.0"), [""; 0]);
        assert_eq!(missing(&files(&names), "1.0.1").len(), 20);
    }

    #[test]
    fn every_manifest_of_a_package_manager_is_filled() {
        let mut names = missing(&Files::new(), "1.0.0-rc.1");
        names.push("ferrum-1.0.0-rc.1-source.tar.gz".into());
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap();
        for (template, _) in TEMPLATES {
            let text = std::fs::read_to_string(root.join(template)).unwrap();
            let filled = fill(&text, &files(&names), "1.0.0-rc.1").unwrap();
            assert!(filled.contains("1.0.0-rc.1"), "{template}");
            if template.ends_with("PKGBUILD") {
                assert!(filled.contains("pkgver=1.0.0rc.1\n"), "{template}");
            }
            if !template.ends_with("version.yaml") && !template.ends_with("locale.yaml") {
                assert!(filled.contains(&"ab".repeat(32)), "{template}");
                assert!(fill(&text, &Files::new(), "1.0.0-rc.1").is_err(), "{template}");
            }
        }
    }

    #[test]
    fn the_update_manifest_names_what_there_is() {
        let text = update(&files(&["ferrum-1.0.0-macos-aarch64.update.tar.gz".into()]), "1.0.0");
        let value: toml::Table = text.unwrap().parse().unwrap();
        let file = value["files"].as_array().unwrap();
        assert_eq!(file.len(), 1);
        assert_eq!(file[0]["platform"].as_str(), Some("macos-aarch64"));
        assert_eq!(file[0]["package"].as_str(), Some("dmg"));
    }
}
