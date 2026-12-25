//! zsh: the marks, and the user's hooks, widgets and prompt as without Ferrum.

use crate::live::{Live, assert_has, assert_lacks, given, is_installed, scratch, start_with};

/// A zsh with `rc` as the user's `.zshrc`; `None` when it is not installed.
///
/// Ubuntu's system file loads the completions and, where their directories are writable by all, as
/// on GitHub's runners, asks a question before the first prompt; this is its own way to skip that.
fn zsh(name: &str, rc: &str) -> Option<Live> {
    let no_question = Some(("skip_global_compinit", "1"));
    let dir = scratch(&format!("zsh-{name}"));
    is_installed("zsh").then(|| start_with("zsh", &dir, (".zshrc", rc), no_question))
}

#[test]
fn zsh_reports_cwd_marks_prompts_and_restores_zdotdir() {
    let Some(mut shell) = zsh("marks", "FERRUM_TEST_RC=loaded\n") else { return };
    shell.check_shell();
    assert_has(&shell.run("true"), "\x1b]133;C");
    shell.check("echo zdotdir-${ZDOTDIR:-unset}", "zdotdir-unset");
    if cfg!(target_os = "macos") {
        // Only macOS has a system file that sets HISTFILE: the history stays in the user's
        // directory (it may pick a per-session file under it), never in ours.
        shell.run("cd ..");
        shell.check("echo histfile-${HISTFILE#$PWD}", "histfile-/");
    }
    shell.close();
}

#[test]
fn zsh_keeps_the_users_hooks_prompt_and_status() {
    let rc = r#"
hook() { echo "hook-saw-$?"; PS1='user-prompt>' }
second() { : }
precmd_functions+=(second hook)
zle-line-init() { print -n widget-ran }
zle -N zle-line-init
setopt ksh_arrays no_unset
"#;
    let Some(mut shell) = zsh("user", rc) else { return };
    let first = shell.prompt();
    assert_has(&first, "\x1b]133;A");
    shell.check_users_hooks("false");
    shell.check("true", "widget-ran");
    shell.run("false");
    shell.check("echo status-$?-", "status-1-");
    shell.close();
}

#[test]
fn zsh_without_prompt_percent_shows_the_prompt_as_it_is() {
    let Some(mut shell) = zsh("percent", "unsetopt prompt_percent; PS1='100%>'\n") else { return };
    for printed in [shell.prompt(), shell.run("true")] {
        assert_has(&printed, "100%>");
        assert_lacks(&printed, "%{");
    }
    shell.close();
}

#[test]
fn zsh_with_err_exit_stays_open_where_it_would_without_us() {
    let Some(mut shell) = zsh("errexit", "setopt err_exit\n") else { return };
    shell.prompt();
    shell.run("! true");
    shell.check("echo al''ive", "alive");
    shell.close();
}

/// Every prompt of a theme has its marks, the first one too.
fn check_theme(shell: &mut Live) {
    for output in [shell.prompt(), shell.run("true"), shell.run("false"), shell.run("")] {
        assert_has(&output, "\x1b]133;A");
        assert_has(&output, "\x1b]7;file://");
    }
}

/// A theme that, like powerlevel10k, keeps its hook the last one and sets PS1 in it.
#[test]
fn zsh_marks_the_prompts_of_a_theme_that_moves_its_hook_last() {
    let rc = r"
theme() { precmd_functions=(${precmd_functions:#theme} theme); PS1='theme>' }
precmd_functions+=(theme)
";
    let Some(mut shell) = zsh("theme", rc) else { return };
    check_theme(&mut shell);
    shell.close();
}

#[test]
fn zsh_marks_the_prompts_of_powerlevel10k() {
    let Some(dir) = given("FERRUM_TEST_P10K") else { return };
    // Its git helper is a program it would download.
    let rc = format!(
        "POWERLEVEL9K_DISABLE_CONFIGURATION_WIZARD=true POWERLEVEL9K_DISABLE_GITSTATUS=true
source '{dir}/powerlevel10k.zsh-theme'\n"
    );
    let Some(mut shell) = zsh("p10k", &rc) else { return };
    check_theme(&mut shell);
    let loaded = ("echo theme-${+functions[p10k]}-", "theme-1-");
    shell.check_clear(("\u{e0b0}", "\x1b[?25h"), loaded);
    shell.close();
}

/// Ctrl+L draws the prompt again, and its mark: with the shell's own widget, with one of the user
/// in its place, and with another one on the key.
#[test]
fn zsh_marks_the_prompt_again_after_ctrl_l() {
    let prompt = "PS1=$'first\\nlast>'\n";
    let own = "mine() { mine_ran=$(( ${mine_ran:-0} + 1 )); zle .clear-screen }\n";
    for (name, widget, expected) in [
        ("plain", String::new(), "ran--"),
        ("widget", format!("{own}zle -N clear-screen mine\n"), "ran-1-"),
        ("binding", format!("{own}zle -N mine\nbindkey '^L' mine\n"), "ran-1-"),
    ] {
        let rc = format!("{prompt}{widget}");
        let Some(mut shell) = zsh(&format!("clear-{name}"), &rc) else { return };
        shell.prompt();
        shell.check_clear(("first", "last>"), ("echo ran-$mine_ran-", expected));
        shell.close();
    }
}
