//! What a start of the real `ferrum` hands to the program that puts a staged update in place, which
//! comes before any window: the arguments and the environment that every later program gets.

#![cfg(target_os = "macos")]
#![allow(clippy::unwrap_used, reason = "test code")]

use std::os::unix::fs::PermissionsExt;
use std::process::{Command, Stdio};

use ferrum_testkit::temp::TempDir;

const SETTING: &str = "MallocSpaceEfficient";

/// `ferrum` started over for its heap before (ADR 0031): neither the setting nor the mark
/// of that start may go on.
#[test]
fn a_start_hands_over_its_own_arguments_and_no_heap_setting() {
    let home = TempDir::new("start").unwrap();
    // The updater knows its installation by the resolved path.
    let root = home.join("").canonicalize().unwrap();
    let (program, state) = (root.join("ferrum"), root.join("state"));
    std::fs::copy(env!("CARGO_BIN_EXE_ferrum"), &program).unwrap();
    std::fs::write(root.join("ferrum-package"), "zip\n").unwrap();
    let files = state.join("update").join("files");
    std::fs::create_dir_all(&files).unwrap();
    let ready = format!("ferrum-staged 1\n999.0.0\nzip\n{}", root.to_str().unwrap());
    std::fs::write(state.join("update").join("ready"), ready).unwrap();
    let updater = files.join("ferrum-update");
    std::fs::write(&updater, "#!/bin/sh\necho \"id $$\"\nprintf 'arg %s\\n' \"$@\"\nenv\n")
        .unwrap();
    std::fs::set_permissions(&updater, PermissionsExt::from_mode(0o700)).unwrap();
    let paths = [&state, &program].map(|path| path.to_str().unwrap());
    // As from a shell, and as from Finder, where `Info.plist` has set it.
    for setting in [None, Some("1")] {
        let mut command = Command::new(&program);
        command.arg("--native-titlebar").env("FERRUM_STATE_DIR", &state).env_remove(SETTING);
        command.envs(setting.map(|value| (SETTING, value))).stdout(Stdio::piped());
        let child = command.spawn().unwrap();
        let id = child.id();
        let told = String::from_utf8(child.wait_with_output().unwrap().stdout).unwrap();
        assert!(told.contains(&format!("id {id}\n")), "the same process: {told}");
        let args: Vec<&str> = told.lines().filter_map(|line| line.strip_prefix("arg ")).collect();
        assert_eq!(args, ["--apply", paths[0], paths[1], "--native-titlebar"]);
        assert!(!told.contains(SETTING), "{told}");
    }
}
