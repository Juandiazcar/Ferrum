//! bash 3.2, 4.4 and 5: the marks, and the user's hooks, traps and options as without Ferrum.

use crate::live::{Live, assert_has, assert_lacks, given, scratch, start, start_with};

/// The bash of the system, macOS's 3.2 when another comes first on `PATH`, and
/// `FERRUM_TEST_BASHES`.
pub(crate) fn bashes() -> Vec<String> {
    let more = std::env::var("FERRUM_TEST_BASHES").unwrap_or_default();
    let more = more.split(':').filter(|path| !path.is_empty());
    ["bash", "/bin/bash"].into_iter().chain(more).map(str::to_owned).collect()
}

/// Runs `check` in every bash with `rc` as the user's `.bashrc`, past the first prompt.
fn each_bash(name: &str, rc: &str, check: impl Fn(&mut Live)) {
    for (index, bash) in bashes().iter().enumerate() {
        eprintln!("{bash}");
        let mut shell = start(bash, &scratch(&format!("bash-{name}-{index}")), (".bashrc", rc));
        assert_lacks(&shell.prompt(), "not found");
        check(&mut shell);
        shell.close();
    }
}

#[test]
fn bash_reports_cwd_and_marks_prompts() {
    for (index, bash) in bashes().iter().enumerate() {
        let dir = scratch(&format!("bash-{index}"));
        let mut shell = start(bash, &dir, (".bashrc", "FERRUM_TEST_RC=loaded\n"));
        shell.check_shell();
        shell.close();
    }
}

/// Before 4.4 bash cannot tell an empty line from a command, so its marks are not checked there.
fn check_marks(shell: &mut Live) {
    let printed =
        shell.run("echo at-least-$(( BASH_VERSINFO[0] * 100 + BASH_VERSINFO[1] >= 404 ))-");
    assert_has(&printed, "\x1b]133;D;0");
    if printed.windows(11).any(|bytes| bytes == b"at-least-1-") {
        assert_has(&printed, "\x1b]133;C");
        assert_lacks(&shell.run(""), "\x1b]133;D");
    }
}

#[test]
fn bash_keeps_the_users_hooks_prompt_and_status() {
    let string = r#"PROMPT_COMMAND='echo "hook-saw-$?"; PS1="user-prompt>"'; set -u"#;
    // Bash 5.1 and later also take a list of hooks; the last one is a theme that sets PS1.
    let list = r#"
if (( BASH_VERSINFO[0] * 100 + BASH_VERSINFO[1] >= 501 )); then
    PROMPT_COMMAND=(': first' 'echo "hook-saw-$?"' 'PS1="user-prompt>"')
else
    PROMPT_COMMAND='echo "hook-saw-$?"; PS1="user-prompt>"'
fi"#;
    for (name, rc) in [("string", string), ("list", list)] {
        each_bash(name, rc, |shell| {
            let printed = shell.run("false");
            for part in ["hook-saw-1", "user-prompt>", "\x1b]133;A", "\x1b]133;D;1"] {
                assert_has(&printed, part);
            }
            shell.run("false");
            shell.check("echo status-$?-", "status-1-");
            shell.run("echo a wo''rd");
            shell.check("echo last-$_-", "last-word-");
            check_marks(shell);
        });
    }
}

#[test]
fn bash_with_errexit_stays_open_where_it_would_without_us() {
    each_bash("errexit", "set -e\n", |shell| {
        shell.run("! true");
        shell.check("echo al''ive", "alive");
        shell.check("cd 'sub \u{e9}'", "sub%20%C3%A9");
    });
}

#[test]
fn bash_runs_the_users_err_trap_only_for_their_commands() {
    each_bash("err", "n=0; set -E; trap 'n=$((n+1))' ERR\n", |shell| {
        shell.run("false");
        shell.check("echo count-$n-", "count-1-");
        shell.run("! true");
        shell.check("echo count-$n-", "count-1-");
    });
}

#[test]
fn bash_hooks_see_the_pipe_status() {
    let string = r#"PROMPT_COMMAND='echo "saw-${PIPESTATUS[*]}-"'"#;
    let list = r#"PROMPT_COMMAND=('echo "saw-${PIPESTATUS[*]}-"' ': more')"#;
    for (name, rc) in [("pipe", string), ("pipes", list)] {
        each_bash(name, rc, |shell| {
            shell.check("false | true | false", "saw-1 0 1-");
        });
    }
}

#[test]
fn a_bash_inside_gets_only_the_users_exported_hook() {
    each_bash("nested", "export PROMPT_COMMAND='echo hook-$SHLVL-'\n", |shell| {
        // The inner bash shares the exported variables only; its own prompt ends with `in>`.
        let printed = shell.run("PS1='in>\\[\\033]133;B\\007\\]' \"$BASH\" --norc --noprofile -i");
        assert_has(&printed, "hook-");
        assert_has(&printed, "in>");
        let again = shell.run("echo in''side");
        for part in ["inside", "hook-"] {
            assert_has(&again, part);
        }
        for output in [&printed, &again] {
            assert_lacks(output, "not found");
        }
        shell.run("exit");
    });
}

/// bash-preexec, loaded in the user's file (before our part) or by hand (after it).
#[test]
fn bash_preexec_runs_its_hooks_for_every_command() {
    let Some(file) = given("FERRUM_TEST_BASH_PREEXEC") else { return };
    let load = format!(
        "source '{file}'; preexec() {{ echo \"pre<$1>\"; }}; precmd() {{ echo \"cmd-$?-\"; }}"
    );
    let check = |shell: &mut Live| {
        for _ in 0..2 {
            let printed = shell.run("false");
            for part in ["pre<false>", "cmd-1-", "\x1b]133;D;1"] {
                assert_has(&printed, part);
            }
        }
        check_marks(shell);
    };
    each_bash("preexec-before", &format!("{load}\n"), check);
    let theme = load.replace("cmd-$?-\";", "cmd-$?-\"; PS1='theme> ';");
    each_bash("preexec-theme", &format!("{theme}\n"), check);
    each_bash("preexec-after", "", |shell| {
        shell.run(&load);
        check(shell);
    });
}

/// Ctrl+L draws the prompt again, and the mark is in it.
#[test]
fn bash_marks_the_prompt_again_after_ctrl_l() {
    each_bash("clear", "PS1='first\\nlast>'\n", |shell| {
        shell.check_clear(("first", "last>"), ("echo al''ive", "alive"));
    });
}

/// readline 8.3 draws a prompt that holds more than ASCII twice when it ends in a mark: the second
/// one, read as the next prompt, would tell the status of the command before.
#[test]
fn bash_draws_a_prompt_that_is_not_ascii_once() {
    let utf8 = Some(("LC_ALL", "C.UTF-8"));
    for (index, bash) in bashes().iter().enumerate() {
        let dir = scratch(&format!("bash-accent-{index}"));
        let mut shell = start_with(bash, &dir, (".bashrc", "PS1='\u{e9}\\$ '\n"), utf8);
        shell.prompt();
        for (line, expected) in [("echo al''ive", "alive"), ("false", "\x1b]133;D;1")] {
            let printed = shell.run(line);
            assert_has(&printed, expected);
            let typed = printed.split(|&byte| byte == b'\n').next().unwrap();
            assert_lacks(typed, "\x1b]133;A"); // the prompt once more, on the row of the line
        }
        shell.close();
    }
}
