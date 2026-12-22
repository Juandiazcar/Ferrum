//! `PowerShell` 7 and Windows `PowerShell`: the marks, and the user's prompt and history.

#[cfg(windows)]
use crate::live::start_with;
use crate::live::{assert_has, assert_lacks, is_installed, scratch, start};

/// Where `PowerShell` 7 looks for the user's profile on Unix; Windows finds it through the
/// account's Documents folder, not the environment, so there it is not loaded.
const PROFILE: &str = ".config/powershell/profile.ps1";

#[test]
fn powershell_7_marks_commands_and_keeps_the_users_prompt() {
    if !is_installed("pwsh") {
        return;
    }
    let dir = scratch("pwsh");
    let rc = "Set-StrictMode -Version Latest
function prompt { \"hook-saw-$(if ($?) { 0 } else { 1 }) user-prompt>\" }
";
    let mut shell = start("pwsh", &dir, (PROFILE, rc));
    let first = shell.prompt();
    assert_has(&first, "\x1b]133;A");
    assert_has(&first, "\x1b]7;file:///");
    if cfg!(unix) {
        shell.check_users_hooks("Get-Item /none");
    }
    shell.check("Set-Location 'sub \u{e9}'", "sub%20%C3%A9");
    let printed = shell.run("echo done");
    assert_has(&printed, "\x1b]133;C");
    assert_has(&printed, "\x1b]133;D;0");
    assert_lacks(&shell.run(""), "\x1b]133;D");
    shell.close();
}

/// A directory name is reported byte for byte, whatever it holds.
#[cfg(unix)]
#[test]
fn powershell_7_escapes_the_directory() {
    if !is_installed("pwsh") {
        return;
    }
    let dir = scratch("pwsh-cwd");
    let names = [
        ("a%41", "/a%2541\x07"),
        ("a%20b#c?d;e", "/a%2520b%23c%3Fd%3Be\x07"),
        ("100% \u{e9} \u{4f60}", "/100%25%20%C3%A9%20%E4%BD%A0\x07"),
    ];
    let mut shell = start("pwsh", &dir, (PROFILE, ""));
    shell.prompt();
    for (name, reported) in names {
        std::fs::create_dir(dir.join("home").join(name)).unwrap();
        shell.check(&format!("Set-Location -LiteralPath '{name}'"), reported);
        shell.run("Set-Location ..");
    }
    shell.close();
}

/// Both forms of a directory, wherever the test runs.
#[test]
fn powershell_7_writes_paths_as_uris() {
    if !is_installed("pwsh") {
        return;
    }
    let mut shell = start("pwsh", &scratch("pwsh-uri"), (PROFILE, ""));
    shell.prompt();
    for (separator, path, uri) in [
        ('\\', r"C:\", "=file:///C:/="),
        ('\\', r"C:\a%41\b #?", "=file:///C:/a%2541/b%20%23%3F="),
        ('\\', r"\\server\a%41", "=file://server/a%2541="),
        ('/', r"/C:/a\b", "=file:///C%3A/a%5Cb="),
    ] {
        shell.check(&format!("'=' + (__FerrumUri '{path}' '{separator}') + '='"), uri);
    }
    shell.close();
}

/// The history holds the user's commands only, and a prompt that returns nothing is the default
/// one.
#[test]
fn powershell_7_keeps_the_history_and_the_default_prompt() {
    if !is_installed("pwsh") {
        return;
    }
    let mut shell = start("pwsh", &scratch("pwsh-default"), (PROFILE, ""));
    shell.prompt();
    shell.run("echo fir''st");
    shell.check("\"history-\" + (Get-History)[0].CommandLine", "history-echo fir''st");
    shell.close();
    if cfg!(unix) {
        let mut shell = start("pwsh", &scratch("pwsh-empty"), (PROFILE, "function prompt { }\n"));
        assert_has(&shell.prompt(), "PS>\x1b]133;B");
        shell.close();
    }
}

#[cfg(windows)]
#[test]
fn powershell_reports_cwd_and_marks_prompts() {
    let dir = scratch("powershell");
    // The default execution policy of desktop Windows: no script file may run. The integration
    // is passed inline, so it must work anyway.
    let restricted = ("PSExecutionPolicyPreference", "Restricted");
    let mut shell = start_with("powershell", &dir, ("unused.txt", ""), Some(restricted));
    let first = shell.prompt();
    assert_has(&first, "\x1b]133;A");
    assert_has(&first, "\x1b]7;file:///");
    shell.check("cd 'sub \u{e9}'", "sub%20%C3%A9");
    shell.check("cmd /c exit 3", "\x1b]133;D;3");
    shell.close();
}

/// Ctrl+L draws the prompt again, and the mark is in it.
#[cfg(unix)]
#[test]
fn powershell_7_marks_the_prompt_again_after_ctrl_l() {
    if !is_installed("pwsh") {
        return;
    }
    let rc = "function prompt { \"first`nlast>\" }\n";
    let mut shell = start("pwsh", &scratch("pwsh-clear"), (PROFILE, rc));
    shell.prompt();
    shell.check_clear(("first", "last>"), ("echo al''ive", "alive"));
    shell.close();
}
