//! `ferrumd`: the Ferrum daemon executable, the composition root of the daemon side.
//!
//! It resolves the per-user directories, takes the single-instance lock (a second daemon of the
//! same user exits at once: the first one serves), writes the handshake nonce, opens the IPC
//! endpoint, loads the settings, and wires the real PTY backend, exit watcher, endpoint, spill
//! files and memory release into [`ferrum_daemon::Daemon`] (ADR 0023: this file is the only place
//! that names them). Logs go to the state directory, never to the terminal (`docs/05` §8), and
//! carry no path, content or environment value (`docs/10` §4): errors are logged by their fixed
//! text and kind only. It takes no arguments; the `FERRUM_*_DIR` variables move its directories
//! (`docs/11` §1), and only the latency test sets [`ECHO_PTY_VAR`], which puts every session on
//! the fake PTY echo of that measurement (`docs/03` §4).

#![forbid(unsafe_code)]

use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, SystemTime};

use anyhow::Context as _;
use ferrum_config::store::{Loaded, Source};
use ferrum_config::{SETTINGS_FILE, Settings};
use ferrum_daemon::echo_pty::{ECHO_PTY_VAR, EchoBackend};
use ferrum_daemon::logging::RotatingFile;
use ferrum_daemon::{ClipSweep, Daemon, DaemonConfig, Ports, SpillFactory, SystemClock};
use ferrum_platform::end_signal::EndSignals;
use ferrum_platform::instance::{self, InstanceLock, LockError};
use ferrum_platform::memory::SystemMemory;
use ferrum_platform::{Dirs, clips, ipc, wake_timer};
use ferrum_pty::PtyBackend;
use ferrum_scrollback::{FileSpill, SpillStore};

/// Prefix and extension of spill files in the run directory.
const SPILL_PREFIX: &str = "spill-";
const SPILL_EXTENSION: &str = "bin";

/// Allocator per ADR 0016: `mimalloc` on macOS, the system allocator elsewhere.
#[cfg(target_os = "macos")]
#[global_allocator]
static GLOBAL: mimalloc::MiMalloc = mimalloc::MiMalloc;

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            // `Display` of the outermost context only: a fixed text, never a source's path.
            tracing::error!(%error, "the daemon stopped");
            ExitCode::FAILURE
        }
    }
}

fn run() -> anyhow::Result<()> {
    let dirs = Dirs::resolve().context("the per-user directories are unknown")?;
    dirs.prepare_runtime().context("the run directory is not usable")?;
    init_logging(&dirs);
    ferrum_platform::memory::map_large_blocks_apart();
    let _lock = match InstanceLock::acquire(&dirs.runtime) {
        Ok(lock) => lock,
        // Another daemon of this user is running and serves the clients.
        Err(LockError::Held) => return Ok(()),
        Err(error) => return Err(error).context("the instance lock failed"),
    };
    let (settings, set_aside) = load_settings(&dirs);
    let clips = Arc::new(OldClips::new(&dirs, &settings));
    wipe(&dirs, &clips); // what a killed daemon left, before a UI can save a clip
    let nonce = instance::write_nonce(&dirs.runtime).context("the nonce could not be written")?;
    let listener = ipc::listen(&dirs.runtime).context("the IPC endpoint could not be opened")?;
    let config = DaemonConfig {
        data_dir: dirs.data.clone(),
        runtime_dir: dirs.runtime.clone(),
        nonce,
        default_shell: ferrum_platform::default_shell(),
        settings,
        settings_file: dirs.config.join(SETTINGS_FILE),
        set_aside,
    };
    let ports = Ports {
        pty: pty_backend(),
        exits: ferrum_pty::native_exit_watch().context("the exit watcher could not start")?,
        listener,
        spill: Box::new(RunDirSpill { dir: dirs.runtime.clone() }),
        memory: Box::new(SystemMemory),
        clips: Arc::clone(&clips) as Arc<dyn ClipSweep>,
        clock: Box::new(SystemClock),
        timer: wake_timer::wake_timer().context("the timer could not be created")?,
    };
    let daemon = Daemon::new(config, ports).context("the daemon could not start")?;
    let signals = EndSignals::watch().context("the signals could not be watched")?;
    daemon.end_on(&signals).context("the signals could not be watched")?;
    let result = daemon.run();
    remove_run_files(&dirs);
    wipe(&dirs, &clips);
    result.context("the event loop failed")
}

/// Removes the spill files and pasted images, which do not outlive the daemon (`docs/10` §4: best
/// effort). It holds the instance lock, so they are no other daemon's.
fn wipe(dirs: &Dirs, clips: &OldClips) {
    remove_spills(&dirs.runtime);
    clips.remove_all();
}

/// The OS backend; the fake PTY echo when the latency test asks for it (read once, here).
fn pty_backend() -> Box<dyn PtyBackend> {
    if std::env::var_os(ECHO_PTY_VAR).is_some() {
        return Box::new(EchoBackend);
    }
    ferrum_pty::native_backend()
}

/// Spill files in the owner-only run directory (`docs/03` §3 rule 11, `docs/10` §3 item 11).
struct RunDirSpill {
    dir: PathBuf,
}

impl RunDirSpill {
    fn path(&self, session: u64) -> PathBuf {
        self.dir.join(format!("{SPILL_PREFIX}{session}.{SPILL_EXTENSION}"))
    }
}

fn remove_spills(dir: &Path) {
    let Ok(entries) = std::fs::read_dir(dir) else { return };
    for path in entries.filter_map(Result::ok).map(|entry| entry.path()) {
        let is_spill = path
            .file_name()
            .and_then(|name| name.to_str())
            .is_some_and(|name| name.starts_with(SPILL_PREFIX) && name.ends_with(SPILL_EXTENSION));
        if is_spill {
            let _removed = std::fs::remove_file(&path); // a leftover only costs disk space
        }
    }
}

impl SpillFactory for RunDirSpill {
    fn create(&self, session: u64, cap: u64) -> Option<Box<dyn SpillStore>> {
        Some(Box::new(FileSpill::new(self.path(session), cap)))
    }
}

/// The pasted images, removed at [`clips::CLIP_MAX_AGE`] (`docs/09` §5), in every directory they
/// were saved in while the daemon runs: the UI saves them where the settings it read at its start
/// say, which may have changed since the daemon read them.
struct OldClips {
    settings: PathBuf,
    default_dir: PathBuf,
    dirs: Mutex<Vec<PathBuf>>,
}

impl OldClips {
    fn new(dirs: &Dirs, settings: &Settings) -> Self {
        let default_dir = dirs.runtime.join(clips::CLIPS_DIR);
        let dir = clips_dir(settings, &default_dir);
        let mut all = vec![default_dir.clone()]; // the settings may have been others before
        all.extend((dir != default_dir).then_some(dir));
        let settings = dirs.config.join(SETTINGS_FILE);
        Self { settings, default_dir, dirs: Mutex::new(all) }
    }

    /// Removes the clips `max_age` old at `now`; when to look again, if any is left.
    fn remove(&self, now: SystemTime, max_age: Duration) -> Option<SystemTime> {
        let dirs = self.dirs.lock().unwrap_or_else(PoisonError::into_inner);
        dirs.iter().filter_map(|dir| clips::remove_old(dir, now, max_age)).min()
    }

    /// Removes every clip (best effort).
    fn remove_all(&self) {
        let _none_left = self.remove(SystemTime::now(), Duration::ZERO);
    }
}

impl ClipSweep for OldClips {
    fn sweep(&self, now: SystemTime) -> Option<SystemTime> {
        // Only read: an unusable file is set aside where the settings are used, not here.
        let read = Settings::read(&self.settings);
        if let Ok(settings) = read {
            let dir = clips_dir(&settings.value, &self.default_dir);
            let mut dirs = self.dirs.lock().unwrap_or_else(PoisonError::into_inner);
            if !dirs.contains(&dir) {
                dirs.push(dir);
            }
        }
        self.remove(now, clips::CLIP_MAX_AGE)
    }
}

/// The settings file, or the defaults when it is missing or unusable; it is then set aside, and
/// its path and that of its backup are given.
fn load_settings(dirs: &Dirs) -> (Settings, Vec<(PathBuf, PathBuf)>) {
    let file = dirs.config.join(SETTINGS_FILE);
    match Settings::load(&file, SystemTime::now()) {
        Ok(Loaded { value, source: Source::Recovered { backup, .. } }) => {
            (value, vec![(file, backup)])
        }
        Ok(loaded) => (loaded.value, Vec::new()),
        Err(error) => {
            tracing::error!(kind = error.kind(), "the settings could not be read; defaults apply");
            (Settings::default(), Vec::new())
        }
    }
}

/// Logs at `warn` and above to the rotating file; a panic is logged with its location only.
fn init_logging(dirs: &Dirs) {
    let Ok(file) = RotatingFile::open(&dirs.state) else { return };
    let subscriber = tracing_subscriber::fmt()
        .with_writer(Mutex::new(file))
        .with_ansi(false)
        .with_max_level(tracing::Level::WARN)
        .finish();
    // Only fails if a subscriber is already set, which nothing else does.
    let _set = tracing::subscriber::set_global_default(subscriber);
    std::panic::set_hook(Box::new(|info| {
        let location = info.location().map(|at| format!("{}:{}", at.file(), at.line()));
        tracing::error!(location, "panic (isolated per session where possible)");
    }));
}

/// Where pasted images are saved (`terminal.clips_dir`, else `runtime_dir/clips`, `docs/09` §5).
fn clips_dir(settings: &Settings, default_dir: &Path) -> PathBuf {
    settings.terminal.clips_dir.clone().unwrap_or_else(|| default_dir.to_owned())
}

/// The socket and nonce of this daemon; the lock file stays (the OS releases the lock).
fn remove_run_files(dirs: &Dirs) {
    for name in [ipc::SOCKET_FILE, instance::NONCE_FILE] {
        let _removed = std::fs::remove_file(dirs.runtime.join(name)); // absent on Windows: fine
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A daemon sweeps for weeks: only another directory is one more.
    #[test]
    fn a_sweep_adds_a_directory_of_clips_once() {
        let missing = Path::new("/nonexistent/ferrum");
        let clips = OldClips {
            settings: missing.join(SETTINGS_FILE), // no file: the default directory
            default_dir: missing.join("clips"),
            dirs: Mutex::new(vec![missing.join("before")]),
        };
        for _ in 0..3 {
            clips.sweep(SystemTime::now());
        }
        let dirs = clips.dirs.into_inner().unwrap_or_else(PoisonError::into_inner);
        assert_eq!(dirs, ["before", "clips"].map(|dir| missing.join(dir)));
    }
}
