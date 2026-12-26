//! Updates (`FR-DIST-002`, `docs/10` §5): at most once a day the signed manifest of the newest
//! release is read; a newer version's files are downloaded, checked and staged in the state
//! directory; the next start of `ferrum` puts them in place. What a package manager installed is
//! left to it.
//!
//! Everything that comes from the network is hostile until the manifest's `minisign` signature
//! holds for a key of this build ([`keys`]): only known hosts over HTTPS and few redirects
//! (`fetch`), bounded sizes, a SHA-256 for each file (`manifest`), plain files inside the
//! staging directory only (`unpack`), never an older version (`check`), and files replaced one
//! atomic rename at a time, so that an interrupted update is finished by the next start
//! (`apply`).

mod apply;
mod check;
mod error;
mod fetch;
mod install;
mod manifest;
mod outcome;
mod running;
mod signature;
mod stage;
mod unpack;
mod version;

pub use apply::{Applied, apply};
pub use check::{Probe, Updater};
pub use error::UpdateError;
pub use fetch::{Reply, Transport};
pub use install::{Installation, Package, own_program};
pub use manifest::PLATFORM;
pub use outcome::{Answer, Outcome, Problem};
pub use running::{LOOK_EVERY, Next, running, running_again};
pub use signature::keys;
pub use stage::{CHECK_EVERY, channel_word, next_check, waiting};
pub use version::Version;

/// The option of `ferrum-update` that looks for an update: a token, the channel and the
/// state directory follow. It prints an [`Answer`].
pub const CHECK_OPTION: &str = "--check";
/// The option of `ferrum-update` that puts the staged update in place: the state directory and
/// the program to start then follow, and that program's arguments.
pub const APPLY_OPTION: &str = "--apply";
/// The option `ferrum` is started with after a staged update was put in place.
pub const UPDATED_OPTION: &str = "--updated";
/// The option `ferrum` is started with after a staged update could not be put in place.
pub const NOT_UPDATED_OPTION: &str = "--not-updated";
/// The option `ferrum` is started with when the staged update waits for a later start.
pub const UPDATE_WAITS_OPTION: &str = "--update-waits";
/// The option `ferrum` is started with when an update stopped halfway and could not be undone.
pub const HALF_UPDATED_OPTION: &str = "--half-updated";
/// The option `ferrum` starts itself with when its files were replaced meanwhile.
pub const RESTARTED_OPTION: &str = "--restarted";
/// The option that makes `ferrum` print its version.
pub const VERSION_OPTION: &str = "--version";

#[cfg(test)]
mod fakes;
#[cfg(test)]
mod tests;
