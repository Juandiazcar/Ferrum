//! What the updater's tests use instead of the maintainer's key and GitHub: a key made for the
//! test, a table of answers, and archives written entry by entry.

use std::cell::RefCell;
use std::collections::HashMap;
use std::io::{Cursor, Write as _};

use flate2::Compression;
use flate2::write::GzEncoder;
use minisign::{KeyAlgorithm, KeyPair};
use tar::{Builder, EntryType, Header};

use super::error::UpdateError;
use super::fetch::{Reply, Transport};

/// A key made for one test.
pub(super) struct Signer(KeyPair);

impl Signer {
    pub(super) fn new() -> Self {
        Self(KeyPair::generate_unencrypted_keypair(KeyAlgorithm::Ed25519).unwrap())
    }

    pub(super) fn public(&self) -> String {
        self.0.pk.to_base64()
    }

    pub(super) fn sign(&self, message: &[u8]) -> String {
        let signature =
            minisign::sign(Some(&self.0.pk), &self.0.sk, Cursor::new(message), Some("test"), None);
        signature.unwrap().into_string()
    }
}

/// A server that knows its answers.
#[derive(Default)]
pub(super) struct Server {
    files: HashMap<String, Vec<u8>>,
    redirects: HashMap<String, String>,
    asked: RefCell<Vec<String>>,
}

impl Server {
    pub(super) fn file(&mut self, url: &str, body: &[u8]) {
        self.files.insert(url.to_owned(), body.to_owned());
    }

    pub(super) fn redirect(&mut self, url: &str, to: &str) {
        self.redirects.insert(url.to_owned(), to.to_owned());
    }

    /// The URLs requested so far.
    pub(super) fn asked(&self) -> Vec<String> {
        self.asked.borrow().clone()
    }
}

impl Transport for Server {
    fn get(&self, url: &str) -> Result<Reply, UpdateError> {
        self.asked.borrow_mut().push(url.to_owned());
        let location = self.redirects.get(url).cloned();
        let body = self.files.get(url).cloned();
        let status = match (&location, &body) {
            (Some(_), _) => 302,
            (None, Some(_)) => 200,
            _ => 404,
        };
        Ok(Reply { status, location, body: Box::new(Cursor::new(body.unwrap_or_default())) })
    }
}

/// An entry of an archive.
#[derive(Clone, Copy)]
pub(super) struct Entry<'a> {
    pub(super) path: &'a str,
    pub(super) kind: EntryType,
    pub(super) mode: u32,
    pub(super) data: &'a [u8],
}

impl<'a> Entry<'a> {
    pub(super) fn file(path: &'a str, data: &'a [u8]) -> Self {
        Self { path, kind: EntryType::Regular, mode: 0o600, data }
    }

    pub(super) fn program(path: &'a str, data: &'a [u8]) -> Self {
        Self { mode: 0o700, ..Self::file(path, data) }
    }

    pub(super) fn folder(path: &'a str) -> Self {
        Self { kind: EntryType::Directory, ..Self::file(path, b"") }
    }
}

/// A `.tar.gz` of `entries`, their paths as they are, however hostile.
pub(super) fn archive(entries: &[Entry<'_>]) -> Vec<u8> {
    let mut builder = Builder::new(GzEncoder::new(Vec::new(), Compression::fast()));
    for entry in entries {
        let mut header = Header::new_ustar();
        let name = &mut header.as_old_mut().name;
        name[..entry.path.len()].copy_from_slice(entry.path.as_bytes());
        header.set_entry_type(entry.kind);
        header.set_mode(entry.mode);
        header.set_size(entry.data.len() as u64);
        header.set_cksum();
        builder.append(&header, entry.data).unwrap();
    }
    let mut gzip = builder.into_inner().unwrap();
    gzip.flush().unwrap();
    gzip.finish().unwrap()
}
