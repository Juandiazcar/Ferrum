//! What only a real window shows: `ferrum` runs a test script in directories of its own and
//! without a daemon, and tells what the system has of its window and its menu bar. The windows
//! open over what the user does, so an ordinary test run leaves these out; CI runs them on every
//! system (`.github/workflows/ci.yml`), and
//! `cargo nextest run -p ferrum-app --test real_window --run-ignored only` does here.

#![allow(clippy::unwrap_used, clippy::panic, reason = "test code")]

use std::process::{Child, Command, ExitStatus, Stdio};
use std::time::{Duration, Instant};

use ferrum_testkit::temp::TempDir;

/// How long `ferrum` has for its script, which needs about a second: a failure deadline.
const DEADLINE: Duration = Duration::from_secs(60);
/// Set for the child of [`a_program_that_never_ends_is_ended`].
const STAYS: &str = "FERRUM_TEST_STAYS";

/// How `child` ended; `None` when it had not by `deadline`, and it is ended then.
fn end_of(child: &mut Child, deadline: Duration) -> Option<ExitStatus> {
    let begun = Instant::now();
    while begun.elapsed() < deadline {
        if let Some(status) = child.try_wait().unwrap() {
            return Some(status);
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    child.kill().unwrap();
    child.wait().unwrap();
    None
}

/// Runs `script` with `settings`; the lines that its step `desktop` wrote and `window.toml`.
fn run(settings: &str, script: &str) -> (String, String) {
    let home = TempDir::new("window").unwrap();
    // On its own: beside `ferrumd` it would start one.
    let program = home.join(format!("ferrum{}", std::env::consts::EXE_SUFFIX));
    std::fs::copy(env!("CARGO_BIN_EXE_ferrum"), &program).unwrap();
    std::fs::create_dir(home.join("config")).unwrap();
    let file = home.join("config").join("settings.toml");
    std::fs::write(file, format!("schema_version = 1\n{settings}")).unwrap();
    let (steps, told) = (home.join("script"), home.join("told"));
    std::fs::write(&steps, script.replace("{told}", &told.display().to_string())).unwrap();
    let mut child = Command::new(&program)
        .env("FERRUM_CONFIG_DIR", home.join("config"))
        .env("FERRUM_DATA_DIR", home.join("data"))
        .env("FERRUM_STATE_DIR", home.join("state"))
        .env("FERRUM_RUNTIME_DIR", home.join("run"))
        .env("FERRUM_TEST_SCRIPT", &steps)
        .stdin(Stdio::null())
        .spawn()
        .unwrap();
    let status = end_of(&mut child, DEADLINE);
    let state = |name| std::fs::read_to_string(home.join("state").join(name)).unwrap_or_default();
    let has_succeeded = status.is_some_and(|status| status.success());
    // `None`: the script did not end in time (no display, no window, a step that waits).
    assert!(has_succeeded, "ferrum ended with {status:?}; its log:\n{}", state("ferrum.log"));
    (std::fs::read_to_string(told).unwrap(), state("window.toml"))
}

#[test]
fn a_program_that_never_ends_is_ended() {
    let mut child = Command::new(std::env::current_exe().unwrap())
        .args(["--exact", "helper_child", "--ignored"])
        .env(STAYS, "1")
        .stdout(Stdio::null())
        .spawn()
        .unwrap();
    assert_eq!(end_of(&mut child, Duration::from_millis(100)), None);
    assert!(child.try_wait().unwrap().is_some(), "it is gone");
}

/// The child of [`a_program_that_never_ends_is_ended`]; nothing when run directly.
#[test]
#[ignore = "the child of another test"]
fn helper_child() {
    while std::env::var_os(STAYS).is_some() {
        std::thread::park();
    }
}

/// However the loop ends (the system may end it without closing a window), the state is kept.
#[test]
#[ignore = "opens windows: run by CI, see the top of this file"]
fn an_app_whose_loop_ends_keeps_the_state_of_its_window() {
    let (told, state) = run("", "desktop {told}\nquit\n");
    assert!(state.contains("width"), "{state}");
    assert!(!told.contains("Frames Unasked"), "the window manager, where there is one: {told}");
}

/// `docs/11` §3: the system composes no accents with the Option keys that are Alt.
#[cfg(target_os = "macos")]
#[test]
#[ignore = "opens windows: run by CI, see the top of this file"]
fn the_system_is_told_which_option_keys_are_alt() {
    for (setting, native) in [("both", "Both"), ("left", "OnlyLeft"), ("none", "None")] {
        let settings = format!("[terminal]\noption_as_alt = \"{setting}\"\n");
        let (told, _) = run(&settings, "desktop {told}\nquit\n");
        assert!(told.contains(&format!("OptionAsAlt {native}\n")), "{told}");
    }
}

/// `docs/03` §4: `AppKit` does not hold up frames to save windows that Ferrum does not restore.
#[cfg(target_os = "macos")]
#[test]
#[ignore = "opens windows: run by CI, see the top of this file"]
fn the_system_is_told_not_to_save_the_windows() {
    let (told, _) = run("", "desktop {told}\nquit\n");
    assert!(told.contains("SavesWindows Some(false)\n"), "{told}");
}

/// `docs/11` §3, `docs/09` §7: Ferrum's menu bar is there and follows the window: in pass-through
/// no item has keys.
#[cfg(target_os = "macos")]
#[test]
#[ignore = "opens windows: run by CI, see the top of this file"]
fn the_menu_bar_follows_the_window() {
    let (told, _) = run("", "desktop {told}\nquit\n");
    assert!(told.contains("Item Quit enabled=true keys=Some"), "{told}");
    assert!(told.contains("Item SelectAll enabled=false"), "{told}");
    assert!(told.contains("Entry Plain"), "off by default: {told}");
    let script = "chord Cmd+Opt+Escape\ndesktop {told}\nquit\n";
    let (told, _) = run("", script);
    let has_keys = told.contains("keys=Some");
    assert_eq!(has_keys, told.contains("Focused false"), "{told}"); // behind another app it has them
}
