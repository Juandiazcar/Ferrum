//! Reading from the release server: which addresses, how many redirects and how many bytes.

use std::fs::File;
use std::io::{Read, Write as _};

use sha2::{Digest as _, Sha256};

use super::error::UpdateError;
use super::manifest::Payload;

/// The hosts updates come from: the releases of the repository and where GitHub keeps their
/// files, to which it redirects.
const HOSTS: [&str; 3] = [
    "https://github.com/",
    "https://release-assets.githubusercontent.com/",
    "https://objects.githubusercontent.com/",
];
/// Redirects followed. Reason: GitHub makes two, from the latest release to its version and from
/// there to the file.
const MAX_REDIRECTS: usize = 3;
/// Bytes read at once.
const CHUNK: usize = 64 * 1_024;

/// An answer of the server.
pub struct Reply {
    /// The HTTP status.
    pub status: u16,
    /// The `Location` header.
    pub location: Option<String>,
    /// The body, read as it arrives.
    pub body: Box<dyn Read>,
}

/// Makes requests: HTTPS in `ferrum-update`, a table in the tests.
pub trait Transport {
    /// Requests `url` once, without following a redirect.
    ///
    /// # Errors
    /// [`UpdateError::Network`].
    fn get(&self, url: &str) -> Result<Reply, UpdateError>;
}

/// Requests `url` and follows redirects between the known hosts.
fn open(transport: &dyn Transport, url: &str) -> Result<Box<dyn Read>, UpdateError> {
    let mut url = url.to_owned();
    for redirects in 0..=MAX_REDIRECTS {
        if !HOSTS.iter().any(|host| url.starts_with(host)) {
            return Err(UpdateError::Address);
        }
        let reply = transport.get(&url)?;
        match (reply.status, reply.location) {
            (200, _) => return Ok(reply.body),
            (301 | 302 | 303 | 307 | 308, Some(next)) => url = next,
            // After a redirect there is a release, without the file it should have.
            (404, _) if redirects == 0 => return Err(UpdateError::Missing),
            (status, _) => return Err(UpdateError::Status(status)),
        }
    }
    Err(UpdateError::Redirects)
}

/// The document at `url`, at most `max` bytes.
///
/// # Errors
/// As [`open`]; [`UpdateError::TooLarge`].
pub(super) fn document(
    transport: &dyn Transport,
    url: &str,
    max: usize,
) -> Result<Vec<u8>, UpdateError> {
    let limit = u64::try_from(max).unwrap_or(u64::MAX).saturating_add(1);
    let mut bytes = Vec::new();
    open(transport, url)?.take(limit).read_to_end(&mut bytes).map_err(|_| UpdateError::Network)?;
    if bytes.len() > max { Err(UpdateError::TooLarge) } else { Ok(bytes) }
}

/// Writes the file at `url` into `file`, which must be `payload`: its size is checked as it
/// arrives and its SHA-256 at the end.
///
/// # Errors
/// As [`open`]; [`UpdateError::TooLarge`], [`UpdateError::Hash`], or the write's.
pub(super) fn download(
    transport: &dyn Transport,
    (url, payload): (&str, &Payload),
    file: &mut File,
) -> Result<(), UpdateError> {
    let mut body = open(transport, url)?;
    let (mut hasher, mut left) = (Sha256::new(), payload.size);
    let mut chunk = vec![0; CHUNK];
    loop {
        let read = body.read(&mut chunk).map_err(|_| UpdateError::Network)?;
        let bytes = chunk.get(..read).unwrap_or_default();
        if bytes.is_empty() {
            break;
        }
        let length = u64::try_from(read).unwrap_or(u64::MAX);
        left = left.checked_sub(length).ok_or(UpdateError::TooLarge)?;
        hasher.update(bytes);
        file.write_all(bytes)?;
    }
    if left == 0 && hasher.finalize().as_slice() == payload.sha256 {
        return Ok(());
    }
    Err(UpdateError::Hash)
}

#[cfg(test)]
mod tests {
    use super::super::fakes::Server;
    use super::*;

    const URL: &str = "https://github.com/a";

    #[test]
    fn redirects_stay_on_the_known_hosts_and_end() {
        let mut server = Server::default();
        server.redirect(URL, "https://release-assets.githubusercontent.com/b");
        server.file("https://release-assets.githubusercontent.com/b", b"body");
        assert_eq!(document(&server, URL, 4).unwrap(), b"body");
        for (from, to) in [
            (URL, "http://github.com/b"),
            (URL, "https://github.com.evil.example/b"),
            (URL, "https://github.com@evil.example/b"),
            (URL, "https://github.com:444/b"),
            (URL, "https://evil.example/https://github.com/"),
            (URL, "/relative"),
            (URL, "file:///etc/passwd"),
        ] {
            server.redirect(from, to);
            assert!(matches!(document(&server, from, 4), Err(UpdateError::Address)), "{to}");
            assert!(!server.asked().contains(&to.to_owned()), "never requested");
        }
        server.redirect(URL, URL);
        assert!(matches!(document(&server, URL, 4), Err(UpdateError::Redirects)));
    }

    #[test]
    fn a_document_has_a_largest_size_and_a_status() {
        let mut server = Server::default();
        server.file(URL, b"12345");
        assert!(matches!(document(&server, URL, 4), Err(UpdateError::TooLarge)));
        let missing = document(&server, "https://github.com/none", 4);
        assert!(matches!(missing, Err(UpdateError::Missing)));
    }

    #[test]
    fn a_download_is_the_file_that_was_signed() {
        let mut server = Server::default();
        server.file(URL, b"payload");
        let sha256: [u8; 32] = Sha256::digest(b"payload").into();
        let got = |size, sha256| {
            let mut file = tempfile();
            download(&server, (URL, &Payload { name: "a".into(), size, sha256 }), &mut file)
        };
        assert!(got(7, sha256).is_ok());
        assert!(matches!(got(6, sha256), Err(UpdateError::TooLarge)), "stopped as it arrives");
        assert!(matches!(got(8, sha256), Err(UpdateError::Hash)), "cut short");
        assert!(matches!(got(7, [0; 32]), Err(UpdateError::Hash)));
    }

    fn tempfile() -> File {
        let dir = ferrum_testkit::temp::TempDir::new("download").unwrap();
        File::create(dir.join("file")).unwrap()
    }
}
