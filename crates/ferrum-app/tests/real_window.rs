//! What only a real window shows: `ferrum` runs a test script in directories of its own and
//! without a daemon, and tells what the system has of its window and its menu bar.

#![allow(clippy::unwrap_used, clippy::print_stderr, reason = "test code")]

use std::process::{Command, Stdio};

use ferrum_testkit::temp::TempDir;

/// Runs `script` with `settings`; the lines that its step `desktop` wrote and `window.toml`.
/// `None` on a computer without a display.
fn run(settings: &str, script: &str) -> Option<(String, String)> {
    let has_display =
        ["DISPLAY", "WAYLAND_DISPLAY"].iter().any(|it| std::env::var_os(it).is_some());
    if cfg!(target_os = "linux") && !has_display {
        eprintln!("skipped: no display");
        return None;
    }
    let home = TempDir::new("window").unwrap();
    // On its own: beside `ferrumd` it would start one.
    let program = home.join(format!("ferrum{}", std::env::consts::EXE_SUFFIX));
    std::fs::copy(env!("CARGO_BIN_EXE_ferrum"), &program).unwrap();
    std::fs::create_dir(home.join("config")).unwrap();
    let file = home.join("config").join("settings.toml");
    std::fs::write(file, format!("schema_version = 1\n{settings}")).unwrap();
    let (steps, told) = (home.join("script"), home.join("told"));
    std::fs::write(&steps, script.replace("{told}", &told.display().to_string())).unwrap();
    let status = Command::new(&program)
        .env("FERRUM_CONFIG_DIR", home.join("config"))
        .env("FERRUM_DATA_DIR", home.join("data"))
        .env("FERRUM_STATE_DIR", home.join("state"))
        .env("FERRUM_RUNTIME_DIR", home.join("run"))
        .env("FERRUM_TEST_SCRIPT", &steps)
        .stdin(Stdio::null())
        .status()
        .unwrap();
    assert!(status.success());
    let state = std::fs::read_to_string(home.join("state").join("window.toml")).unwrap_or_default();
    Some((std::fs::read_to_string(told).unwrap(), state))
}

/// However the loop ends (the system may end it without closing a window), the state is kept.
#[test]
fn an_app_whose_loop_ends_keeps_the_state_of_its_window() {
    let Some((_, state)) = run("", "desktop {told}\nquit\n") else { return };
    assert!(state.contains("width"), "{state}");
}

/// `docs/11` §3: the system composes no accents with the Option keys that are Alt.
#[cfg(target_os = "macos")]
#[test]
fn the_system_is_told_which_option_keys_are_alt() {
    for (setting, native) in [("both", "Both"), ("left", "OnlyLeft"), ("none", "None")] {
        let settings = format!("[terminal]\noption_as_alt = \"{setting}\"\n");
        let (told, _) = run(&settings, "desktop {told}\nquit\n").unwrap();
        assert!(told.contains(&format!("OptionAsAlt {native}\n")), "{told}");
    }
}

/// `docs/11` §3, `docs/09` §7: Ferrum's menu bar is there and follows the window: in pass-through
/// no item has keys.
#[cfg(target_os = "macos")]
#[test]
fn the_menu_bar_follows_the_window() {
    let (told, _) = run("", "desktop {told}\nquit\n").unwrap();
    assert!(told.contains("Item Quit enabled=true keys=Some"), "{told}");
    assert!(told.contains("Item SelectAll enabled=false"), "{told}");
    assert!(told.contains("Entry Plain"), "off by default: {told}");
    let script = "chord Cmd+Opt+Escape\ndesktop {told}\nquit\n";
    let (told, _) = run("", script).unwrap();
    let has_keys = told.contains("keys=Some");
    assert_eq!(has_keys, told.contains("Focused false"), "{told}"); // behind another app it has them
}
