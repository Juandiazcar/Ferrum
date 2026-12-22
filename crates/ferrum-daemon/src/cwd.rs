//! The working directory a shell reports with `OSC 7` (`file://host/path`, percent-encoded), as
//! a path to remember for the session (FR-SESS-008: shells are respawned in their last cwd), and
//! for the UI's status bar and branch (`docs/09` §1, FR-PROJ-004).

use std::fmt::Write as _;
use std::path::{Path, PathBuf};

use ferrum_proto::Text;

const SCHEME: &str = "file://";
/// Radix of a percent escape.
const HEX: u32 = 16;

/// The working directory of a session as its clients know it.
#[derive(Debug, Default)]
pub(crate) struct Known {
    /// The URI announced last.
    pub(crate) uri: Option<Text>,
    /// Its shell sends `OSC 7`: the system is not asked (`docs/11` §2: OSC 7 first).
    pub(crate) is_from_shell: bool,
}

/// `path` as the URI a shell would send with `OSC 7`: the form clients know. The bytes a URI
/// cannot hold are escaped, so the path is never lossy (`docs/11` §4). For Unix paths: only Linux
/// tells where a program works ([`ferrum_pty::PtyChild::foreground_cwd`]).
pub fn to_uri(path: &Path) -> String {
    let mut uri = String::from(SCHEME);
    for &byte in path.as_os_str().as_encoded_bytes() {
        if byte.is_ascii_alphanumeric() || b"/-._~".contains(&byte) {
            uri.push(char::from(byte));
        } else {
            // Writing to a `String` cannot fail.
            let _written = write!(uri, "%{byte:02X}");
        }
    }
    uri
}

/// The local path of an `OSC 7` URI; `None` when it is not a `file` URI with an absolute path or
/// is badly escaped. The host part is ignored (the shell runs on this machine or reports its
/// remote host; either way only the path is kept).
pub fn from_uri(uri: &str) -> Option<PathBuf> {
    let rest = uri.strip_prefix(SCHEME)?;
    let path = rest.get(rest.find('/')?..)?;
    let path = local_path(percent_decode(path)?)?;
    path.is_absolute().then_some(path)
}

/// The decoded bytes as a path: on Unix the bytes themselves (a path need not be UTF-8,
/// `docs/11` §4: never lossy).
#[cfg(unix)]
#[expect(clippy::unnecessary_wraps, reason = "the signature of the Windows form, which can fail")]
fn local_path(decoded: Vec<u8>) -> Option<PathBuf> {
    use std::os::unix::ffi::OsStringExt as _;
    Some(PathBuf::from(std::ffi::OsString::from_vec(decoded)))
}

/// The decoded bytes as a path: on Windows UTF-8 text (a Windows path is UTF-16, which OSC 7
/// carries as UTF-8).
#[cfg(windows)]
fn local_path(decoded: Vec<u8>) -> Option<PathBuf> {
    windows_path(decoded).map(PathBuf::from)
}

/// The decoded bytes as the path of a drive (`/C:/Users/...`, the form shells send), the only one
/// taken on Windows: any other names a share of another computer (opening it would send the
/// user's credentials there), a device, or nothing absolute (`//host`, `\\host`, `/\`, `\\?\`,
/// `\\.\`, `/??/`).
#[cfg(any(windows, test))]
fn windows_path(decoded: Vec<u8>) -> Option<String> {
    let mut text = String::from_utf8(decoded).ok()?;
    if text.starts_with('/') {
        text.remove(0);
    }
    let is_on_drive = matches!(
        text.as_bytes(),
        [drive, b':', b'/' | b'\\', ..] if drive.is_ascii_alphabetic()
    );
    is_on_drive.then_some(text)
}

fn percent_decode(text: &str) -> Option<Vec<u8>> {
    let mut out = Vec::with_capacity(text.len());
    let mut bytes = text.bytes();
    while let Some(byte) = bytes.next() {
        if byte != b'%' {
            out.push(byte);
            continue;
        }
        let high = char::from(bytes.next()?).to_digit(HEX)?;
        let low = char::from(bytes.next()?).to_digit(HEX)?;
        out.push(u8::try_from(high * HEX + low).ok()?);
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn osc7_uris_become_paths() {
        #[cfg(unix)]
        assert_eq!(from_uri("file://host/home/a%20b"), Some(PathBuf::from("/home/a b")));
        #[cfg(windows)]
        assert_eq!(from_uri("file://host/C:/Users/a%20b"), Some(PathBuf::from("C:/Users/a b")));
        assert_eq!(from_uri("http://host/x"), None);
        assert_eq!(from_uri("file://host/bad%2"), None);
        assert_eq!(from_uri("file://host"), None);
    }

    /// `docs/10` §1: what a program prints never makes Ferrum reach for another computer.
    #[test]
    fn on_windows_only_a_drive_is_a_directory() {
        let path = |uri: &str| windows_path(percent_decode(uri.strip_prefix("file://h")?)?);
        for (uri, expected) in [
            ("file://h/C:/Users/a%20b", "C:/Users/a b"),
            ("file://h/c:/", "c:/"),
            (r"file://h/D:\x", r"D:\x"),
            ("file://h/%43%3A%2Fx", "C:/x"),
        ] {
            assert_eq!(path(uri).as_deref(), Some(expected), "{uri}");
        }
        for uri in [
            "file://h//host/share",
            "file://h/%2Fhost/share",
            "file://h%2F%2Fhost/share",
            r"file://h/\\host\share",
            "file://h/%5C%5Chost%5Cshare",
            r"file://h/\host\share",
            "file://h/%5Chost/share",
            r"file://h\\host\share",
            r"file://h/\\?\C:\x",
            r"file://h/\\.\pipe\x",
            "file://h//?/UNC/host/share",
            "file://h//./C:/x",
            "file://h/??/C:/x",
            "file://h/%3F%3F/UNC/host/share",
            "file://h/C:",
            "file://h/C:x",
            "file://h/share",
            "file://h//C:/x",
            "file://h/",
        ] {
            assert_eq!(path(uri), None, "{uri}");
        }
    }

    #[cfg(unix)]
    #[test]
    fn a_path_that_is_not_utf8_keeps_its_bytes() {
        use std::os::unix::ffi::OsStrExt as _;
        let path = from_uri("file://host/tmp/%FF%FE").unwrap();
        assert_eq!(path.as_os_str().as_bytes(), b"/tmp/\xff\xfe");
        assert_eq!(to_uri(&path), "file:///tmp/%FF%FE");
        let odd = Path::new("/a b/50%/ñ#?");
        assert_eq!(from_uri(&to_uri(odd)).as_deref(), Some(odd));
    }
}
