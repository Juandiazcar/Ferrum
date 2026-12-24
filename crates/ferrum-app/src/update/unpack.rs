//! Unpacking an update: a `.tar.gz` with one folder, whose name is dropped. Only plain files and
//! folders with plain names are taken; anything else means that the archive is not one of ours,
//! and none of it is used.

use std::collections::BTreeSet;
use std::fs::{self, File};
use std::io::{self, Read};
use std::path::{Component, Path, PathBuf};

use ferrum_platform::private_fs::{Shared, share};
use flate2::read::GzDecoder;
use tar::{Archive, EntryType};

use super::error::UpdateError;

/// Most bytes an update holds once unpacked. Reason: it is about 25 MB; a small archive that
/// unpacks to more is a trap.
const MAX_UNPACKED: u64 = 128 << 20;
/// Most files and folders. Reason: there are about 20.
const MAX_ENTRIES: usize = 256;
/// Longest path.
const MAX_PATH: usize = 200;
/// The permission bits that make a file a program.
const PROGRAM_BITS: u32 = 0o111;
/// Names Windows gives to devices.
const DEVICES: [&str; 6] = ["con", "prn", "aux", "nul", "com", "lpt"];

/// Unpacks `archive` into the empty folder `into`; returns the files, their paths relative to it.
///
/// # Errors
/// [`UpdateError::Archive`] for an archive that is not one of ours, [`UpdateError::Unpacked`],
/// or the write's error.
pub(super) fn unpack(archive: File, into: &Path) -> Result<BTreeSet<PathBuf>, UpdateError> {
    let limited = Limited { inner: GzDecoder::new(archive), left: MAX_UNPACKED };
    let mut archive = Archive::new(limited);
    let mut files = BTreeSet::new();
    for (count, entry) in archive.entries().map_err(unreadable)?.enumerate() {
        let mut entry = entry.map_err(unreadable)?;
        if count >= MAX_ENTRIES {
            return Err(UpdateError::Archive);
        }
        let Some(path) = inner_path(&entry.path_bytes())? else { continue };
        let target = into.join(&path);
        match entry.header().entry_type() {
            EntryType::Directory => fs::create_dir_all(&target)?,
            EntryType::Regular => {
                if let Some(parent) = target.parent() {
                    fs::create_dir_all(parent)?;
                }
                let mode = entry.header().mode().map_err(unreadable)?;
                write_file(&mut entry, &target)?;
                let kind = if mode & PROGRAM_BITS == 0 { Shared::File } else { Shared::Program };
                share(&target, kind)?;
                files.insert(path);
            }
            _ => return Err(UpdateError::Archive),
        }
    }
    Ok(files)
}

fn write_file(entry: &mut impl Read, target: &Path) -> Result<(), UpdateError> {
    // `create_new`: a second entry of one name, in any case, is refused.
    let mut file = File::create_new(target).map_err(|error| match error.kind() {
        io::ErrorKind::AlreadyExists => UpdateError::Archive,
        _ => UpdateError::Io(error),
    })?;
    let mut chunk = vec![0; 64 * 1_024];
    loop {
        let read = entry.read(&mut chunk).map_err(unreadable)?;
        let bytes = chunk.get(..read).unwrap_or_default();
        if bytes.is_empty() {
            break;
        }
        io::Write::write_all(&mut file, bytes)?;
    }
    Ok(file.sync_all()?)
}

/// The error of reading the archive: its own, or the size limit's.
#[allow(clippy::needless_pass_by_value, reason = "used as a function of `map_err`")]
fn unreadable(error: io::Error) -> UpdateError {
    if error.kind() == io::ErrorKind::FileTooLarge {
        UpdateError::Unpacked
    } else {
        UpdateError::Archive
    }
}

/// The path of an entry without the archive's one folder; `None` for that folder itself.
fn inner_path(bytes: &[u8]) -> Result<Option<PathBuf>, UpdateError> {
    let text = str::from_utf8(bytes).map_err(|_| UpdateError::Archive)?;
    if text.is_empty() || text.len() > MAX_PATH {
        return Err(UpdateError::Archive);
    }
    let mut parts = Vec::new();
    for part in Path::new(text).components() {
        match part {
            Component::Normal(part) => {
                parts
                    .push(part.to_str().filter(|part| is_plain(part)).ok_or(UpdateError::Archive)?);
            }
            _ => return Err(UpdateError::Archive),
        }
    }
    let inner: PathBuf = parts.iter().skip(1).collect();
    Ok(Some(inner).filter(|path| !path.as_os_str().is_empty()))
}

/// Whether `part` is a name that every system takes as it is.
fn is_plain(part: &str) -> bool {
    let is_plain_byte = |byte: u8| byte.is_ascii_alphanumeric() || b"._- +@".contains(&byte);
    let stem =
        part.split('.').next().unwrap_or_default().trim_end_matches(|c: char| c.is_ascii_digit());
    part.bytes().all(is_plain_byte)
        && !part.ends_with(['.', ' '])
        && !DEVICES.iter().any(|device| stem.eq_ignore_ascii_case(device))
}

/// A reader that fails after `left` more bytes.
struct Limited<R> {
    inner: R,
    left: u64,
}

impl<R: Read> Read for Limited<R> {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        let read = self.inner.read(buffer)?;
        self.left = self
            .left
            .checked_sub(u64::try_from(read).unwrap_or(u64::MAX))
            .ok_or(io::ErrorKind::FileTooLarge)?;
        Ok(read)
    }
}

#[cfg(test)]
mod tests {
    use super::super::fakes::{Entry, archive};
    use super::*;
    use ferrum_testkit::temp::TempDir;
    use flate2::Compression;
    use flate2::write::GzEncoder;

    fn unpacked(entries: &[Entry<'_>]) -> (TempDir, Result<BTreeSet<PathBuf>, UpdateError>) {
        let dir = TempDir::new("unpack").unwrap();
        fs::write(dir.join("a.tar.gz"), archive(entries)).unwrap();
        fs::create_dir(dir.join("in")).unwrap();
        let result = unpack(File::open(dir.join("a.tar.gz")).unwrap(), &dir.join("in"));
        (dir, result)
    }

    #[test]
    fn files_are_unpacked_without_the_folder_of_the_archive() {
        let (dir, files) = unpacked(&[
            Entry::folder("top/"),
            Entry::program("top/ferrum", b"program"),
            Entry::file("top/share/icon+1.png", b"icon"),
        ]);
        let expected = ["ferrum", "share/icon+1.png"].map(PathBuf::from);
        assert_eq!(files.unwrap().into_iter().collect::<Vec<_>>(), expected);
        assert_eq!(fs::read(dir.join("in").join("ferrum")).unwrap(), b"program");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt as _;
            let mode = |name: &str| {
                fs::metadata(dir.join("in").join(name)).unwrap().permissions().mode() & 0o777
            };
            assert_eq!((mode("ferrum"), mode("share/icon+1.png")), (0o755, 0o644));
        }
    }

    #[test]
    fn nothing_leaves_the_folder() {
        for path in [
            "../evil",
            "top/../../evil",
            "/evil",
            "top/a/../../../evil",
            "top/..",
            "top/c:evil",
            r"top\..\..\evil",
            "top/nul",
            "top/COM1.txt",
            "top/a.",
            "top/a ",
            "top/\u{202e}a",
        ] {
            let (dir, result) = unpacked(&[Entry::file(path, b"x")]);
            assert!(matches!(result, Err(UpdateError::Archive)), "{path}");
            assert!(!dir.join("evil").exists() && !Path::new("/evil").exists(), "{path}");
        }
    }

    #[test]
    fn links_and_devices_are_refused() {
        for kind in [EntryType::Symlink, EntryType::Link, EntryType::Fifo, EntryType::Char] {
            let link = Entry { kind, ..Entry::file("top/link", b"") };
            let (_dir, result) = unpacked(&[link, Entry::file("top/link/evil", b"x")]);
            assert!(matches!(result, Err(UpdateError::Archive)), "{kind:?}");
        }
    }

    #[test]
    fn a_name_comes_once() {
        let (_dir, result) = unpacked(&[Entry::file("top/a", b"1"), Entry::file("top/a", b"2")]);
        assert!(matches!(result, Err(UpdateError::Archive)));
    }

    #[test]
    fn a_bomb_is_stopped() {
        let many: Vec<String> = (0..=MAX_ENTRIES).map(|n| format!("top/{n}")).collect();
        let many: Vec<Entry<'_>> = many.iter().map(|path| Entry::file(path, b"")).collect();
        assert!(matches!(unpacked(&many).1, Err(UpdateError::Archive)), "too many files");
        let mut limited = Limited { inner: io::repeat(0), left: 100_000 };
        let error = io::copy(&mut limited, &mut io::sink()).unwrap_err();
        assert!(matches!(unreadable(error), UpdateError::Unpacked));
    }

    /// 129 MiB of zeros are 600 KB packed.
    #[test]
    fn an_archive_that_unpacks_to_too_much_is_stopped() {
        let dir = TempDir::new("unpack").unwrap();
        let size = 129 << 20;
        let gzip = GzEncoder::new(File::create(dir.join("a")).unwrap(), Compression::fast());
        let mut builder = tar::Builder::new(gzip);
        let mut header = tar::Header::new_ustar();
        header.set_path("top/ferrum").unwrap();
        header.set_mode(0o755);
        header.set_size(size);
        header.set_cksum();
        builder.append(&header, io::repeat(0).take(size)).unwrap();
        builder.into_inner().unwrap().finish().unwrap();
        fs::create_dir(dir.join("in")).unwrap();
        let result = unpack(File::open(dir.join("a")).unwrap(), &dir.join("in"));
        assert!(matches!(result, Err(UpdateError::Unpacked)));
        let written = fs::metadata(dir.join("in").join("ferrum")).unwrap().len();
        assert!(written <= MAX_UNPACKED, "{written}");
    }

    #[test]
    fn what_is_no_archive_is_refused() {
        let dir = TempDir::new("unpack").unwrap();
        fs::write(dir.join("a"), b"not an archive").unwrap();
        let result = unpack(File::open(dir.join("a")).unwrap(), &dir.join(""));
        assert!(matches!(result, Err(UpdateError::Archive)));
        let whole = archive(&[Entry::file("top/a", &[7; 5_000])]);
        fs::write(dir.join("cut"), whole.get(..whole.len() / 2).unwrap()).unwrap();
        fs::create_dir(dir.join("in")).unwrap();
        assert!(unpack(File::open(dir.join("cut")).unwrap(), &dir.join("in")).is_err());
    }
}
