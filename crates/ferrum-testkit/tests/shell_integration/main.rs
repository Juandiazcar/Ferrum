//! FR-SESS-005 with real shells: the injected bootstrap loads the user's startup file, reports the
//! working directory (OSC 7) and marks prompts and exit statuses (OSC 133). The shells run with a
//! private `HOME` under the target directory, never the real user's files.
//!
//! bash, zsh and fish are tested on Unix and `PowerShell` 7 everywhere, each when it is installed:
//! a missing shell skips its tests with a message, unless `FERRUM_TEST_SHELLS` names it (CI does,
//! so a runner that loses a shell fails). Windows `PowerShell` is part of Windows. Variables name
//! what a system does not install: `FERRUM_TEST_BASHES` more bash programs (`:` between them),
//! `FERRUM_TEST_BASH_PREEXEC` the file `bash-preexec.sh` and `FERRUM_TEST_P10K` the directory of
//! powerlevel10k.

#![allow(
    clippy::unwrap_used,
    clippy::print_stderr,
    reason = "test code: a failed expectation is a failed test, and a skip says so"
)]

#[cfg(unix)]
mod bash;
#[cfg(unix)]
mod bash_debug;
mod live;
mod powershell;
#[cfg(unix)]
mod zsh;

#[cfg(unix)]
use std::path::Path;

#[cfg(unix)]
use ferrum_pty::shell_integration;
#[cfg(unix)]
use live::{assert_has, is_installed, scratch, start};

#[cfg(unix)]
#[test]
fn fish_reports_cwd_marks_prompts_and_keeps_the_users() {
    if !is_installed("fish") {
        return;
    }
    let dir = scratch("fish");
    let rc = "set -g FERRUM_TEST_RC loaded
function fish_prompt; echo -n \"hook-saw-$status user-prompt>\"; end
";
    let mut shell = start("fish", &dir, (".config/fish/config.fish", rc));
    shell.check_shell();
    shell.check_users_hooks("false");
    shell.close();
}

/// Ctrl+L draws the prompt again, and its mark: with the shell's own binding and with the user's.
#[cfg(unix)]
#[test]
fn fish_marks_the_prompt_again_after_ctrl_l() {
    if !is_installed("fish") {
        return;
    }
    let prompt = "function fish_prompt; echo first; echo -n 'last>'; end\n";
    let own = "function fish_user_key_bindings
  bind \\cl 'set -g mine_ran 1; clear; commandline -f repaint'
end\n";
    for (name, bindings, expected) in [("plain", "", "ran--"), ("binding", own, "ran-1-")] {
        let dir = scratch(&format!("fish-clear-{name}"));
        let rc = format!("{prompt}{bindings}");
        let mut shell = start("fish", &dir, (".config/fish/config.fish", &rc));
        shell.prompt();
        shell.check_clear(("first", "last>"), ("echo \"ran-$mine_ran-\"", expected));
        // A prompt function set later has no mark in it: from its second time on it is
        // printed before.
        shell.end = b"later>";
        shell.run("function fish_prompt; echo -n 'la''ter>'; end");
        assert_has(&shell.run("true"), "\x1b]133;A");
        shell.close();
    }
}

#[cfg(unix)]
#[test]
fn bootstrap_files_are_private() {
    use std::os::unix::fs::PermissionsExt;
    let dir = scratch("private").join("bootstrap");
    std::fs::create_dir_all(dir.join("zsh")).unwrap();
    std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o755)).unwrap();
    // A file left by an earlier run with looser permissions is tightened too.
    std::fs::write(dir.join("ferrum.bash"), b"old").unwrap();
    std::fs::set_permissions(dir.join("ferrum.bash"), std::fs::Permissions::from_mode(0o644))
        .unwrap();
    shell_integration::write_bootstrap_files(&dir).unwrap();
    let mode = |path: &Path| std::fs::metadata(path).unwrap().permissions().mode() & 0o777;
    assert_eq!(mode(&dir), 0o700);
    assert_eq!(mode(&dir.join("zsh")), 0o700);
    for file in ["ferrum.bash", "ferrum.fish", "zsh/.zshenv"] {
        assert_eq!(mode(&dir.join(file)), 0o600, "{file}");
    }
}
