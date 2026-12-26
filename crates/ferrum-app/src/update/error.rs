//! Why an update did not happen.

use std::io;

/// Why an update did not happen. No text holds a path, a URL or file content (`docs/10` §4).
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum UpdateError {
    /// This build has no key to check updates with.
    #[error("this build has no update key")]
    NoKey,
    /// The server could not be reached, or the connection broke.
    #[error("the network failed")]
    Network,
    /// There is nothing at the address that was asked for.
    #[error("the server has no such page")]
    Missing,
    /// The server answered with this status.
    #[error("the server answered {0}")]
    Status(u16),
    /// A URL that is not HTTPS, or on a host updates never come from.
    #[error("an address updates never come from")]
    Address,
    /// Too many redirects.
    #[error("too many redirects")]
    Redirects,
    /// More bytes than allowed or announced.
    #[error("more data than allowed")]
    TooLarge,
    /// The manifest is not signed by a key of this build.
    #[error("the signature is not valid")]
    Signature,
    /// The manifest is signed and does not make sense.
    #[error("the manifest is not usable")]
    Manifest,
    /// A file is not the one of the manifest.
    #[error("a file is not the one that was signed")]
    Hash,
    /// An archive that holds what an update never does.
    #[error("the archive is not usable")]
    Archive,
    /// An archive that unpacks to more than an update ever does.
    #[error("the archive unpacks to more than allowed")]
    Unpacked,
    /// The new version does not run on this computer.
    #[error("the new version does not run here")]
    DoesNotRun,
    /// Another Ferrum is updating.
    #[error("another update is under way")]
    Busy,
    /// The program is in use, so it cannot be replaced now.
    #[error("the program is in use")]
    InUse,
    /// The update stopped halfway, and the files it replaced could not be put back.
    #[error("the previous version could not be put back")]
    Halfway,
    /// A file could not be read or written.
    #[error("a file could not be read or written ({:?})", .0.kind())]
    Io(#[from] io::Error),
}
