//! The update manifest (`docs/06` §8): `update.toml`, signed, with the version and, for each
//! platform and package, the file to download, its size and its SHA-256. `cargo xtask dist
//! manifest` writes it.

use serde::Deserialize;

use super::error::UpdateError;
use super::install::Package;
use super::version::Version;
use ferrum_config::{Schema, store};

/// Version of the manifest's format.
const SCHEMA: Schema = Schema { name: "update", current: 1, migrations: &[] };
/// Bytes of a SHA-256.
const HASH_LEN: usize = 32;
/// Largest download. Reason: a package is about 10 MB; the cap bounds what a mistake costs.
pub(super) const MAX_DOWNLOAD: u64 = 64 << 20;
/// Longest file name.
const MAX_NAME: usize = 128;

/// This computer in the manifest, such as `macos-aarch64`.
pub const PLATFORM: &str = platform();

const fn platform() -> &'static str {
    match (cfg!(target_os = "macos"), cfg!(windows), cfg!(target_arch = "aarch64")) {
        (true, _, true) => "macos-aarch64",
        (true, _, false) => "macos-x86_64",
        (_, true, true) => "windows-aarch64",
        (_, true, false) => "windows-x86_64",
        (_, _, true) => "linux-aarch64",
        _ => "linux-x86_64",
    }
}

#[derive(Debug, Deserialize)]
struct Text {
    version: String,
    #[serde(default)]
    files: Vec<FileText>,
}

#[derive(Debug, Deserialize)]
struct FileText {
    platform: String,
    package: String,
    name: String,
    size: u64,
    sha256: String,
}

/// A file to download.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Payload {
    pub(super) name: String,
    pub(super) size: u64,
    pub(super) sha256: [u8; HASH_LEN],
}

/// A manifest whose signature was checked.
#[derive(Debug)]
pub(super) struct Manifest {
    pub(super) version: Version,
    files: Vec<FileText>,
}

impl Manifest {
    /// Reads a manifest.
    ///
    /// # Errors
    /// [`UpdateError::Manifest`].
    pub(super) fn parse(bytes: &[u8]) -> Result<Self, UpdateError> {
        let text = str::from_utf8(bytes).map_err(|_| UpdateError::Manifest)?;
        let (text, _) = store::parse::<Text>(text, &SCHEMA).map_err(|_| UpdateError::Manifest)?;
        let version = text.version.parse().map_err(|_| UpdateError::Manifest)?;
        Ok(Self { version, files: text.files })
    }

    /// The file for `package` on this computer, if the release has one.
    ///
    /// # Errors
    /// [`UpdateError::Manifest`] when its entry is not usable.
    pub(super) fn payload(&self, package: Package) -> Result<Option<Payload>, UpdateError> {
        let is_ours =
            |file: &&FileText| file.platform == PLATFORM && file.package == package.name();
        let Some(file) = self.files.iter().find(is_ours) else { return Ok(None) };
        let sha256 = hash(&file.sha256).ok_or(UpdateError::Manifest)?;
        if !is_plain_name(&file.name) || file.size == 0 || file.size > MAX_DOWNLOAD {
            return Err(UpdateError::Manifest);
        }
        Ok(Some(Payload { name: file.name.clone(), size: file.size, sha256 }))
    }
}

/// Whether `name` is one plain file name: it becomes the end of a URL.
fn is_plain_name(name: &str) -> bool {
    let is_plain = |byte: u8| byte.is_ascii_alphanumeric() || b"._-".contains(&byte);
    !name.is_empty()
        && name.len() <= MAX_NAME
        && !name.starts_with('.')
        && name.bytes().all(is_plain)
}

/// The bytes of a SHA-256 written in hexadecimal.
fn hash(text: &str) -> Option<[u8; HASH_LEN]> {
    let digits = text.as_bytes();
    if digits.len() != HASH_LEN * 2 || !digits.iter().all(u8::is_ascii_hexdigit) {
        return None;
    }
    let mut bytes = [0; HASH_LEN];
    for (byte, pair) in bytes.iter_mut().zip(digits.as_chunks::<2>().0) {
        *byte = u8::from_str_radix(str::from_utf8(pair).ok()?, 16).ok()?;
    }
    Some(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn with(name: &str, size: &str, sha256: &str) -> String {
        format!(
            "schema_version = 1\nversion = \"1.2.3\"\n[[files]]\nplatform = \"{PLATFORM}\"\n\
             package = \"zip\"\nname = \"{name}\"\nsize = {size}\nsha256 = \"{sha256}\"\n"
        )
    }

    #[test]
    fn the_file_of_this_platform_and_package_is_found() {
        let hex = "0f".repeat(32);
        let manifest = Manifest::parse(with("ferrum.tar.gz", "7", &hex).as_bytes()).unwrap();
        assert_eq!(manifest.version.to_string(), "1.2.3");
        let payload = manifest.payload(Package::Zip).unwrap().unwrap();
        assert_eq!(payload, Payload { name: "ferrum.tar.gz".into(), size: 7, sha256: [15; 32] });
        assert_eq!(manifest.payload(Package::Dmg).unwrap(), None);
    }

    #[test]
    fn unusable_entries_are_refused() {
        let hex = "0f".repeat(32);
        let too_large = (MAX_DOWNLOAD + 1).to_string();
        for (name, size, sha256) in [
            ("../evil", "7", hex.as_str()),
            ("a/b", "7", &hex),
            ("a?b", "7", &hex),
            (".hidden", "7", &hex),
            ("", "7", &hex),
            ("a", "0", &hex),
            ("a", &too_large, &hex),
            ("a", "7", "0f"),
            ("a", "7", &"zz".repeat(32)),
            ("a", "7", &"+f".repeat(32)),
        ] {
            let manifest = Manifest::parse(with(name, size, sha256).as_bytes()).unwrap();
            assert!(manifest.payload(Package::Zip).is_err(), "{name} {size} {sha256}");
        }
    }

    #[test]
    fn what_is_no_manifest_is_refused() {
        for text in [
            "",
            "not toml [",
            "schema_version = 1\nversion = \"../1\"\n",
            "schema_version = 9\nversion = \"1.0.0\"\n",
        ] {
            assert!(Manifest::parse(text.as_bytes()).is_err(), "{text}");
        }
        assert!(Manifest::parse(b"\xff").is_err());
    }
}
