//! The working directory a shell reports with `OSC 7` (`file://host/path`, percent-encoded), as
//! a path to remember for the session (FR-SESS-008: shells are respawned in their last cwd), and
//! for the UI's status bar and branch (`docs/09` §1, FR-PROJ-004).

use std::path::PathBuf;

const SCHEME: &str = "file://";
/// Radix of a percent escape.
const HEX: u32 = 16;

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
/// carries as UTF-8); shells send `/C:/Users/...`, the drive after the slash.
#[cfg(windows)]
fn local_path(decoded: Vec<u8>) -> Option<PathBuf> {
    let text = String::from_utf8(decoded).ok()?;
    let local = match text.as_bytes() {
        [b'/', drive, b':', ..] if drive.is_ascii_alphabetic() => text.get(1..)?,
        _ => text.as_str(),
    };
    Some(PathBuf::from(local))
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

    #[cfg(unix)]
    #[test]
    fn a_path_that_is_not_utf8_keeps_its_bytes() {
        use std::os::unix::ffi::OsStrExt as _;
        let path = from_uri("file://host/tmp/%FF%FE").unwrap();
        assert_eq!(path.as_os_str().as_bytes(), b"/tmp/\xff\xfe");
    }
}
