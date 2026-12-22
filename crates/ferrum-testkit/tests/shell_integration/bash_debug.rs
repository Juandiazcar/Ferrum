//! bash with a `DEBUG` trap of the user, which runs before every simple command: it sees what it
//! sees in a plain bash, and never a command of Ferrum.

use std::path::Path;
use std::time::Duration;

use crate::bash::bashes;
use crate::live::{assert_has, assert_lacks, given, scratch, start, start_plain};

/// The end of every prompt here, with Ferrum and without.
const END: &str = "@>";
/// A trap that logs the commands it sees.
const LOG: &str = r#"trap 'printf "%s\n" "$BASH_COMMAND" >>"$HOME/log"' DEBUG"#;
/// The lines typed in most tests: a directory with a name to escape, and an empty line.
const LINES: [&str; 5] = ["false", "true", "cd 'sub \u{e9}'", "", "echo do''ne"];

/// What a shell printed, and what its trap logged.
struct Ran {
    printed: Vec<u8>,
    log: String,
}

/// Runs `lines` in `bash`, with the integration or plain, after `rc` as the user's `.bashrc`.
fn run(bash: &str, dir: &Path, rc: &str, lines: &[&str]) -> Ran {
    let is_plain = dir.ends_with("plain");
    let start = if is_plain { start_plain } else { start };
    let mut shell = start(bash, dir, (".bashrc", rc));
    shell.end = END.as_bytes();
    let mut printed = shell.prompt();
    for line in lines {
        printed.extend(shell.run(line));
    }
    shell.close();
    let log = std::fs::read_to_string(dir.join("home").join("log")).unwrap_or_default();
    Ran { printed, log }
}

/// Runs `lines` in every bash with Ferrum and plain: the logs are the same, and hold something.
/// Returns what the shells with Ferrum printed.
#[track_caller]
fn compare(name: &str, rc: &str, lines: &[&str]) -> Vec<Vec<u8>> {
    let each = bashes().into_iter().enumerate().map(|(index, bash)| {
        let dir = scratch(&format!("debug-{name}-{index}"));
        let dirs = ["plain", "ferrum"].map(|kind| dir.join(kind));
        for dir in &dirs {
            std::fs::create_dir_all(dir.join("home").join("sub \u{e9}")).unwrap();
        }
        let [plain, ours] = dirs.map(|dir| run(&bash, &dir, rc, lines));
        assert_eq!(ours.log, plain.log, "{bash}, {name}");
        assert!(!plain.log.is_empty(), "{bash}, {name}");
        ours.printed
    });
    each.collect()
}

#[test]
fn a_debug_trap_sees_the_users_commands_only() {
    let hooks = r"PROMPT_COMMAND='printf idle; last=1'";
    let list = r"PROMPT_COMMAND=('printf idle' 'last=1')";
    for (name, hook) in [("alone", ""), ("hook", hooks), ("list", list)] {
        // The user's file goes on after it sets the trap.
        let rc = format!("PS1='{END}'\n{LOG}\n{hook}\nn=1\n");
        for printed in compare(name, &rc, &LINES) {
            for part in ["\x1b]133;A", "\x1b]133;B", "\x1b]133;D;1", "sub%20%C3%A9", "done"] {
                assert_has(&printed, part);
            }
        }
    }
}

#[test]
fn a_debug_trap_set_or_changed_later_sees_the_users_commands_only() {
    let changed = LOG.replace("%s", "later %s");
    let lines = [LOG, "true", &changed, "false", "trap - DEBUG", "true", LOG, "true"];
    compare("later", &format!("PS1='{END}'\n"), &lines);
}

/// A prompt set after every command loses our marks, and putting them back takes a command: the
/// start of the prompt and the directory are told without one.
#[test]
fn a_debug_trap_and_a_prompt_set_every_time_go_together() {
    let rc = format!("theme() {{ PS1='{END}'; }}\nPROMPT_COMMAND=theme\n{LOG}\n");
    for printed in compare("theme", &rc, &LINES) {
        for part in ["\x1b]133;A", "sub%20%C3%A9"] {
            assert_has(&printed, part);
        }
    }
    // Without the trap nothing is missing.
    let rc = format!("theme() {{ PS1='{END}'; }}\nPROMPT_COMMAND=theme\necho rc >>log\n");
    for printed in compare("theme-alone", &rc, &LINES) {
        assert_has(&printed, "\x1b]133;D;1");
        assert_has(&printed, "\x1b]133;B");
    }
}

#[test]
fn a_debug_trap_with_functrace_sees_the_users_commands_only() {
    let rc = format!("PS1='{END}'\nset -T\n{LOG}\nPROMPT_COMMAND='printf idle'\n");
    compare("functrace", &rc, &LINES);
    let rc = format!("mkdir -p 'a%41 b'\nPS1='{END}'\n");
    let lines = [LOG, "set -T", "cd 'a%41 b'", "true"];
    for printed in compare("functrace-later", &rc, &lines) {
        assert_has(&printed, "/a%2541 b\x07");
    }
    let rc = format!("theme() {{ PS1='{END}'; }}\nPROMPT_COMMAND=theme\nset -T\n{LOG}\n");
    compare("functrace-theme", &rc, &LINES);
}

/// The trap reads back as the user wrote it, in the startup file and at the prompt.
#[test]
fn a_debug_trap_shows_its_own_text() {
    let trap = r#"trap ': "it'\''s mine"' DEBUG"#;
    let rc = format!(
        "PS1='{END}'\n{LOG}\n{trap}\ntrap 'true' INT\ntrap -p DEBUG INT >log\ntrap >>log\n"
    );
    let lines = ["trap -p DEBUG >>log", "trap -p >>log", "declare -F >>log"];
    compare("text", &rc, &lines[..2]);
    compare("text-reset", &format!("{rc}trap - debug INT\n"), &lines[..2]);
    compare("text-old-form", &format!("{rc}trap DEBUG\ntrap - SIGDEBUG\n"), &lines[..2]);
}

/// The trap of a title leaves the one of the user's hook, and that of a timer counts no idle time.
#[test]
fn a_title_and_a_timer_in_a_debug_trap_work_as_without_us() {
    let rc = format!(
        r#"PS1='{END}'
trap 'printf "<%s>" "$BASH_COMMAND"; start=${{start:-$SECONDS}}' DEBUG
hook() {{ took=$((SECONDS - start)); echo "took-$took-"; unset start; printf "<idle>"; }}
PROMPT_COMMAND=hook
"#
    );
    for (index, bash) in bashes().iter().enumerate() {
        let dir = scratch(&format!("debug-title-{index}"));
        let mut shell = start(bash, &dir, (".bashrc", &rc));
        shell.end = END.as_bytes();
        shell.prompt();
        std::thread::sleep(Duration::from_millis(2_100));
        let printed = shell.run("true");
        assert_has(&printed, "took-0-");
        assert_lacks(&printed, "ferrum");
        let title = printed.iter().rposition(|byte| *byte == b'<').unwrap();
        assert_has(printed.get(title..).unwrap(), "<idle>");
        shell.close();
    }
}

/// Whether `bash` is 5.3 or later.
fn is_5_3(bash: &str) -> bool {
    let check = "(( BASH_VERSINFO[0] * 100 + BASH_VERSINFO[1] >= 503 ))";
    std::process::Command::new(bash).args(["-c", check]).status().unwrap().success()
}

/// bash-preexec has the trap for itself, and calls the user's from its own hooks. In bash 5.3 it
/// leaves the trap to the user, so there a prompt set every time has the marks it has without it.
#[test]
fn a_debug_trap_under_bash_preexec_sees_the_users_commands_only() {
    let Some(file) = given("FERRUM_TEST_BASH_PREEXEC") else { return };
    let hook = r#"preexec() { printf "pre %s\n" "$1" >>"$HOME/log"; }"#;
    for (name, prompt) in [
        ("preexec", format!("PS1='{END}'")),
        ("preexec-theme", format!("precmd() {{ PS1='{END}'; }}")),
    ] {
        let rc = format!("{LOG}\n{prompt}\nsource '{file}'\n{hook}\n");
        for (printed, bash) in compare(name, &rc, &LINES).iter().zip(bashes()) {
            assert_has(printed, "\x1b]133;A");
            if name == "preexec" || !is_5_3(&bash) {
                assert_has(printed, "\x1b]133;B");
                assert_has(printed, "\x1b]133;D;1");
            }
        }
    }
}

/// `$?`, PIPESTATUS and `$_` are those of the last command, in PS1 and at the prompt.
#[test]
fn the_prompt_and_the_next_command_see_the_status_as_without_us() {
    let rc = format!("PS1='st-$?-{END}'\n");
    let see = r#"echo "$? ${PIPESTATUS[*]} $_" >>"$HOME/log""#;
    for printed in compare("status", &rc, &["cd 'sub \u{e9}'", "false | (exit 3)", see]) {
        assert_has(&printed, "st-3-");
    }
}
