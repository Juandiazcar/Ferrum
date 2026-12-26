//! The spawn request of a session: its shell profile (FR-SESS-004), the session environment
//! (FR-SESS-007), its working directory (the last known one, else its project root: FR-PROJ-003,
//! FR-SESS-008) and shell integration (FR-SESS-005).

use std::ffi::OsString;
use std::path::{Path, PathBuf};

use ferrum_config::Profile;
use ferrum_pty::{EnvOp, PtySize, SpawnSpec, session_env, shell_integration};

use crate::config::DaemonConfig;

/// Everything about one spawn that is not in the settings.
pub(crate) struct Launch<'a> {
    /// Runtime id of the session, for `FERRUM_SESSION_ID`.
    pub(crate) session: u64,
    /// The project, for `FERRUM_PROJECT_ID`.
    pub(crate) project: String,
    /// The profile asked for, `None` for the default one.
    pub(crate) profile: Option<&'a str>,
    /// Where the child starts.
    pub(crate) cwd: PathBuf,
    /// Initial terminal size.
    pub(crate) size: PtySize,
}

/// The profile named `name`, else the settings' default profile; `None` for the login shell.
fn find_profile<'a>(config: &'a DaemonConfig, name: Option<&str>) -> Option<&'a Profile> {
    let shells = &config.settings.shells;
    let by_name = |wanted: &str| shells.profiles.iter().find(|profile| profile.name == wanted);
    name.and_then(by_name).or_else(|| shells.default_profile.as_deref().and_then(by_name))
}

/// The program and arguments of `profile`, else the login shell.
fn command_of(config: &DaemonConfig, profile: Option<&Profile>) -> (OsString, Vec<OsString>) {
    match profile {
        Some(profile) => {
            (OsString::from(&profile.command), profile.args.iter().map(OsString::from).collect())
        }
        None => (config.default_shell.clone(), Vec::new()),
    }
}

/// The name of the profile that `name` starts now (`docs/09` §2): its own, else the login shell's.
pub(crate) fn profile_name(config: &DaemonConfig, name: Option<&str>) -> String {
    let shell = Path::new(&config.default_shell);
    find_profile(config, name).map_or_else(
        || shell.file_stem().unwrap_or(shell.as_os_str()).to_string_lossy().into_owned(),
        |profile| profile.name.clone(),
    )
}

/// The file name of the program that the profile named `name` starts now, for `SessionEvent::Program`.
pub(crate) fn program_name(config: &DaemonConfig, name: Option<&str>) -> String {
    let (program, _args) = command_of(config, find_profile(config, name));
    let program = Path::new(&program);
    program.file_name().unwrap_or(program.as_os_str()).to_string_lossy().into_owned()
}

/// The command of the profile named `profile` as the user wrote it, to show (never to run).
pub(crate) fn command_line(config: &DaemonConfig, profile: Option<&str>) -> String {
    let (program, args) = command_of(config, find_profile(config, profile));
    let mut line = program.to_string_lossy().into_owned();
    for arg in &args {
        line.push(' ');
        line.push_str(&arg.to_string_lossy());
    }
    line
}

/// The spawn request for `launch`.
pub(crate) fn spawn_spec(config: &DaemonConfig, launch: &Launch<'_>) -> SpawnSpec {
    let profile = find_profile(config, launch.profile);
    let mut env = session_env(&launch.session.to_string(), &launch.project);
    let own = profile.into_iter().flat_map(|profile| &profile.env);
    env.extend(own.map(|(name, value)| (name.into(), EnvOp::Set(value.into()))));
    let (program, args) = command_of(config, profile);
    let cwd = profile_cwd(profile, &launch.cwd);
    let mut spec = SpawnSpec { program, args, cwd, env, size: launch.size };
    if profile.is_none_or(|profile| profile.shell_integration) {
        // `None` means the shell has no integration script or got other arguments: unchanged.
        let _shell = shell_integration::inject(&mut spec, &config.shell_integration_dir());
    }
    spec
}

/// A profile's own directory wins over the session's only when the session has none that exists.
fn profile_cwd(profile: Option<&Profile>, session_cwd: &Path) -> PathBuf {
    if session_cwd.is_dir() {
        return session_cwd.to_path_buf();
    }
    profile.and_then(|profile| profile.cwd.clone()).unwrap_or_else(|| session_cwd.to_path_buf())
}

#[cfg(test)]
mod tests {
    use super::*;
    use ferrum_config::Settings;
    use ferrum_pty::PtySize;
    use std::num::NonZeroU16;

    /// The spawn of a profile that runs `bash`, changed by `edit`.
    fn bash(edit: impl FnOnce(&mut Profile)) -> SpawnSpec {
        let mut profile = Profile::new("bash", "bash");
        edit(&mut profile);
        let mut settings = Settings::default();
        settings.shells.profiles = vec![profile];
        settings.shells.default_profile = Some("bash".to_owned());
        spawn_with(settings)
    }

    /// The spawn of a session that names no profile.
    fn spawn_with(settings: Settings) -> SpawnSpec {
        let config = DaemonConfig {
            set_aside: Vec::new(),
            data_dir: PathBuf::new(),
            runtime_dir: PathBuf::from("/run"),
            nonce: [0; _],
            default_shell: "sh".into(),
            settings,
            settings_file: PathBuf::new(),
        };
        let one = NonZeroU16::MIN;
        let size = PtySize { cols: one, rows: one, cell: (0, 0) };
        let cwd = PathBuf::new();
        spawn_spec(&config, &Launch { session: 1, project: "p".into(), profile: None, cwd, size })
    }

    /// `FR-SESS-004` and the model: without a default profile a session runs the login shell, so
    /// adding a profile does not change what every new session runs.
    #[test]
    fn profiles_without_a_default_leave_the_login_shell() {
        let mut settings = Settings::default();
        settings.shells.profiles = vec![Profile::new("fish", "fish")];
        assert_eq!(spawn_with(settings.clone()).program, "sh");
        settings.shells.default_profile = Some("fish".to_owned());
        assert_eq!(spawn_with(settings).program, "fish");
    }

    #[test]
    fn a_profile_can_turn_shell_integration_off() {
        assert_eq!(bash(|_| ()).args.first().unwrap(), "--rcfile");
        assert_eq!(bash(|profile| profile.shell_integration = false).args.len(), 0);
    }
}
