//! The shells of this computer (`FR-SESS-004`, `docs/11` §1), for the profiles the settings
//! offer: on Unix the login shell, those of `/etc/shells` and the known ones on the `PATH`; on
//! Windows PowerShell 7, Windows PowerShell, `cmd`, Git Bash and the WSL distributions.

use std::ffi::{OsStr, OsString};
#[cfg(windows)]
use std::path::Path;
use std::path::PathBuf;

/// Shells listed. Reason: a computer has a handful; `/etc/shells` and WSL are not ours to trust
/// with the size of the list.
pub const MAX_SHELLS: usize = 32;

/// A shell found.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InstalledShell {
    /// Its name: the program's (`zsh`), or what Windows calls it.
    pub name: String,
    /// Its program.
    pub program: PathBuf,
    /// The program's arguments.
    pub args: Vec<String>,
}

/// The shells of this computer, each name once. It reads files and, on Windows, asks `wsl.exe`:
/// not for the main thread.
pub fn installed_shells() -> Vec<InstalledShell> {
    let mut shells: Vec<InstalledShell> = Vec::new();
    for shell in found() {
        if shells.len() < MAX_SHELLS && shells.iter().all(|known| known.name != shell.name) {
            shells.push(shell);
        }
    }
    shells
}

/// The first `name` of the directories of `path` (a `PATH`).
fn on_path(path: &OsStr, name: &str) -> Option<PathBuf> {
    std::env::split_paths(path)
        .filter(|dir| dir.is_absolute())
        .map(|dir| dir.join(name))
        .find(|program| program.is_file())
}

fn path_variable() -> OsString {
    std::env::var_os("PATH").unwrap_or_default()
}

#[cfg(unix)]
fn found() -> Vec<InstalledShell> {
    let list = std::fs::read_to_string(super::SHELLS_FILE).unwrap_or_default();
    unix_shells(&super::default_shell(), &list, &path_variable())
}

/// Shells people use that a package manager may not add to `/etc/shells` (`FR-SESS-004`).
#[cfg(unix)]
const KNOWN: [&str; 4] = ["bash", "zsh", "fish", "pwsh"];
/// What `/etc/shells` lists on some systems and is no shell to work in.
#[cfg(unix)]
const NOT_SHELLS: [&str; 5] = ["tmux", "screen", "git-shell", "nologin", "false"];

#[cfg(unix)]
fn unix_shells(login: &OsStr, list: &str, path: &OsStr) -> Vec<InstalledShell> {
    let listed =
        list.lines().map(str::trim).filter(|line| line.starts_with('/')).map(PathBuf::from);
    let known = KNOWN.iter().filter_map(|name| on_path(path, name));
    std::iter::once(PathBuf::from(login))
        .chain(listed)
        .chain(known)
        .filter(|program| program.is_file())
        .filter_map(|program| {
            let name = program.file_name()?.to_str()?.to_owned();
            let is_shell = !NOT_SHELLS.contains(&name.as_str());
            is_shell.then_some(InstalledShell { name, program, args: Vec::new() })
        })
        .collect()
}

#[cfg(windows)]
fn found() -> Vec<InstalledShell> {
    let path = path_variable();
    let plain = [
        ("PowerShell", "pwsh.exe"),
        ("Windows PowerShell", "powershell.exe"),
        ("Command Prompt", "cmd.exe"),
    ];
    let shell = |name: &str, program, args| InstalledShell { name: name.to_owned(), program, args };
    let mut shells: Vec<InstalledShell> = plain
        .into_iter()
        .filter_map(|(name, file)| Some(shell(name, on_path(&path, file)?, Vec::new())))
        .collect();
    let git =
        [("ProgramFiles", r"Git\bin\bash.exe"), ("LocalAppData", r"Programs\Git\bin\bash.exe")]
            .into_iter()
            .filter_map(|(base, file)| Some(Path::new(&std::env::var_os(base)?).join(file)))
            .find(|program| program.is_file());
    shells.extend(git.map(|bash| shell("Git Bash", bash, vec!["--login".into(), "-i".into()])));
    if let Some(wsl) = on_path(&path, "wsl.exe") {
        let names = distributions(&wsl);
        shells.extend(names.iter().map(|n| shell(n, wsl.clone(), vec!["-d".into(), n.clone()])));
    }
    shells
}

/// The names `wsl -l -q` prints. It waits for them (a few tenths of a second, at most
/// [`WSL_WAIT`]): only the helper process of the settings asks.
#[cfg(windows)]
fn distributions(wsl: &Path) -> Vec<String> {
    use std::io::Read as _;
    use std::os::windows::process::CommandExt as _;
    use std::process::{Command, Stdio};
    use std::time::{Duration, Instant};

    /// `wsl.exe` answers at once unless its service is starting.
    const WSL_WAIT: Duration = Duration::from_secs(2);
    /// Between two looks at whether it ended.
    const LOOK: Duration = Duration::from_millis(10);
    /// Far more than any list of names.
    const MAX_OUTPUT: u64 = 16 * 1_024;
    /// `CREATE_NO_WINDOW`: no console window flashes.
    const NO_WINDOW: u32 = 0x0800_0000;

    let mut command = Command::new(wsl);
    command.args(["-l", "-q"]).creation_flags(NO_WINDOW);
    command.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::null());
    let Ok(mut child) = command.spawn() else { return Vec::new() };
    let end = Instant::now() + WSL_WAIT;
    let is_done = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status.success(),
            Ok(None) if Instant::now() < end => std::thread::sleep(LOOK),
            _ => break false,
        }
    };
    if !is_done {
        let _killed = child.kill(); // it may have ended meanwhile
        let _reaped = child.wait();
        return Vec::new();
    }
    let mut output = Vec::new();
    let read = child.stdout.take().map(|out| out.take(MAX_OUTPUT).read_to_end(&mut output));
    if matches!(read, Some(Ok(_))) { distribution_names(&output) } else { Vec::new() }
}

/// The names in the output of `wsl -l -q`: UTF-16, one per line.
#[cfg(any(windows, test))]
fn distribution_names(output: &[u8]) -> Vec<String> {
    let units = output.as_chunks::<2>().0.iter();
    let text: String =
        char::decode_utf16(units.map(|&pair| u16::from_le_bytes(pair))).flatten().collect();
    let names = text.lines().map(|line| line.trim_matches(['\u{feff}', '\0', ' ', '\r']));
    // Docker Desktop's are its machinery, not places to work in.
    let is_shown = |name: &&str| !name.is_empty() && !name.starts_with("docker-desktop");
    names.filter(is_shown).map(str::to_owned).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_names_of_distributions_are_read_from_utf16() {
        let output: Vec<u8> = "\u{feff}Ubuntu-24.04\r\ndocker-desktop\r\n\r\nDebian\r\n"
            .encode_utf16()
            .flat_map(u16::to_le_bytes)
            .collect();
        assert_eq!(distribution_names(&output), ["Ubuntu-24.04", "Debian"]);
        assert_eq!(distribution_names(&[0xff]), Vec::<String>::new());
    }

    #[test]
    fn this_computer_has_shells_and_names_none_twice() {
        let shells = installed_shells();
        assert!(!shells.is_empty() && shells.len() <= MAX_SHELLS);
        for (index, shell) in shells.iter().enumerate() {
            assert!(shell.program.is_file(), "{shell:?}");
            assert!(shells[..index].iter().all(|other| other.name != shell.name), "{shell:?}");
        }
    }

    #[cfg(unix)]
    #[test]
    fn the_login_shell_is_first_and_what_is_no_shell_is_left_out() {
        let dir = std::env::temp_dir().join(format!("ferrum-shells-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = |name: &str| {
            let path = dir.join(name);
            std::fs::write(&path, b"").unwrap();
            path
        };
        let (zsh, sh, fish, tmux) = (file("zsh"), file("sh"), file("fish"), file("tmux"));
        let list =
            format!("# shells\n{}\n{}\n{}/gone\n", sh.display(), tmux.display(), dir.display());
        let shells = unix_shells(zsh.as_os_str(), &list, dir.as_os_str());
        let programs: Vec<&PathBuf> = shells.iter().map(|shell| &shell.program).collect();
        assert_eq!(programs, [&zsh, &sh, &zsh, &fish], "each name once later");
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
