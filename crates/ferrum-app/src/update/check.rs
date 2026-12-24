//! A check: the manifest, its signature, the version and, when Ferrum updates itself here, the
//! download and staging of the new one.

use std::fs::File;
use std::io::Seek as _;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use ferrum_config::Channel;

use super::error::UpdateError;
use super::fetch::{Transport, document, download};
use super::install::Installation;
use super::manifest::{Manifest, Payload};
use super::outcome::{Answer, Outcome, Problem};
use super::signature::verify;
use super::stage::{Ready, Stage, UNFINISHED, next_check};
use super::unpack::unpack;
use super::version::Version;

/// The releases of the repository.
const RELEASES: &str = concat!(env!("CARGO_PKG_REPOSITORY"), "/releases");
/// Largest manifest and signature. Reason: they are about 2 KiB and 300 bytes.
const MAX_MANIFEST: usize = 64 * 1_024;
const MAX_SIGNATURE: usize = 4 * 1_024;

/// Runs a program that was unpacked and tells whether it says that it is this version.
pub type Probe<'a> = &'a dyn Fn(&Path, Version) -> bool;

/// What a check needs.
pub struct Updater<'a> {
    /// Makes the requests.
    pub transport: &'a dyn Transport,
    /// The keys the manifest may be signed with.
    pub keys: &'a [&'a str],
    /// The state directory.
    pub state: &'a Path,
    /// The installation, when Ferrum updates it itself.
    pub installation: Option<Installation>,
    /// The version that runs.
    pub version: Version,
    /// Tries the new version.
    pub probe: Probe<'a>,
}

impl Updater<'_> {
    /// Looks for a version newer than this one on `channel`, and stages it. Within a day of the
    /// last check nothing is asked of the network (`FR-DIST-002`), and the answer is that one's.
    ///
    /// # Errors
    /// [`UpdateError`] when no check could be made.
    pub fn check(&self, channel: Channel, now: SystemTime) -> Result<Answer, UpdateError> {
        // Before anything is asked of the network: a build without a key has no use for it.
        if self.keys.is_empty() {
            return Err(UpdateError::NoKey);
        }
        let stage = Stage::open(self.state)?;
        let next = next_check(self.state, now);
        if next > now {
            return Ok(Answer { outcome: self.last(&stage, channel), next });
        }
        stage.note_check(now, (channel, UNFINISHED))?;
        let outcome = self.look(&stage, channel).unwrap_or_else(|error| Outcome::from(&error));
        stage.note_check(now, (channel, outcome))?;
        Ok(Answer { outcome, next: next_check(self.state, now) })
    }

    /// What the last check found, as far as it still holds.
    fn last(&self, stage: &Stage, channel: Channel) -> Outcome {
        match stage.last_outcome(channel) {
            // Installed since.
            Outcome::Ready(found) | Outcome::Available(found) if found <= self.version => {
                Outcome::Current
            }
            // Dropped since, as it could not be put in place.
            Outcome::Ready(_) if stage.ready().is_none() => Outcome::Failed(Problem::NotPlaced),
            outcome => outcome,
        }
    }

    /// Asks for the manifest. What was staged before stays usable or is dropped, never half
    /// changed.
    fn look(&self, stage: &Stage, channel: Channel) -> Result<Outcome, UpdateError> {
        let Some(manifest) = self.manifest(channel)? else {
            // As below: no release, or none any more.
            stage.clear()?;
            return Ok(Outcome::Current);
        };
        let version = manifest.version;
        if version <= self.version || (version.is_prerelease() && channel == Channel::Stable) {
            // Also a staged one that was withdrawn since.
            stage.clear()?;
            return Ok(Outcome::Current);
        }
        let Some(installation) = self.installation.as_ref().filter(|here| here.is_writable())
        else {
            return Ok(Outcome::Available(version));
        };
        let is_staged = |ready: Ready| {
            ready.version == version.to_string()
                && ready.installation().as_ref() == Some(installation)
        };
        if stage.ready().is_some_and(is_staged) {
            return Ok(Outcome::Ready(version));
        }
        stage.clear()?;
        let Some(payload) = manifest.payload(installation.package)? else {
            return Ok(Outcome::Available(version));
        };
        let staged = self.stage(stage, installation, (version, &payload));
        if staged.is_err() {
            stage.clear()?;
        }
        staged.map(|()| Outcome::Ready(version))
    }

    /// The manifest of the newest release of `channel`; `None` when it has no release.
    fn manifest(&self, channel: Channel) -> Result<Option<Manifest>, UpdateError> {
        // GitHub's "latest" is the newest release that is no pre-release; the newest of all is
        // copied to a release of its own (`.github/workflows/release.yml`).
        let from = match channel {
            Channel::Beta => "download/channel-beta",
            _ => "latest/download",
        };
        let url = format!("{RELEASES}/{from}/update.toml");
        let manifest = match document(self.transport, &url, MAX_MANIFEST) {
            Err(UpdateError::Missing) => return Ok(None),
            manifest => manifest?,
        };
        let signature = document(self.transport, &format!("{url}.minisig"), MAX_SIGNATURE)?;
        let signature = String::from_utf8(signature).map_err(|_| UpdateError::Signature)?;
        verify(self.keys, &manifest, &signature)?;
        Manifest::parse(&manifest).map(Some)
    }

    /// Downloads, checks, unpacks and tries the new version, then declares it ready.
    fn stage(
        &self,
        stage: &Stage,
        installation: &Installation,
        (version, payload): (Version, &Payload),
    ) -> Result<(), UpdateError> {
        let url = format!("{RELEASES}/download/v{version}/{}", payload.name);
        let mut file =
            File::options().read(true).write(true).create_new(true).open(stage.download())?;
        download(self.transport, (&url, payload), &mut file)?;
        // The same open file: what is unpacked is what was checked.
        file.rewind()?;
        let folder = stage.files();
        std::fs::create_dir(&folder)?;
        let files = unpack(file, &folder)?;
        let program = installation.entry("ferrum");
        let programs = [&program, &installation.entry("ferrum-update")];
        if programs.iter().any(|program| !files.contains(*program)) {
            return Err(UpdateError::Archive);
        }
        // Before the installation is touched: a version this computer cannot run stays out.
        if !(self.probe)(&folder.join(&program), version) {
            return Err(UpdateError::DoesNotRun);
        }
        std::fs::remove_file(stage.download())?;
        let files: Vec<PathBuf> = files.into_iter().collect();
        let (package, root) = (installation.package.name().to_owned(), installation.root.clone());
        stage.set_ready(&Ready { version: version.to_string(), package, root, files })
    }
}
