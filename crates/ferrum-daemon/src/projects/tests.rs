//! What a start does with the files a killed daemon left.

use std::process::{Command, Stdio};

use ferrum_testkit::temp::TempDir;

use super::*;

/// The id of a process that ended.
fn ended() -> u32 {
    let mut child = Command::new(std::env::current_exe().unwrap())
        .arg("--list")
        .stdout(Stdio::null())
        .spawn()
        .unwrap();
    child.wait().unwrap();
    child.id()
}

/// `NFR-REL-02`: only half-written files of Ferrum's own form, whose writer ended.
#[test]
fn a_start_removes_the_half_written_files_of_an_ended_daemon_only() {
    let dir = TempDir::new("projects").unwrap();
    std::fs::create_dir(dir.join(PROJECTS_DIR)).unwrap();
    let (file, ended, alive) = (ProjectId::new_random().file_name(), ended(), std::process::id());
    let own =
        [format!("{PROJECTS_DIR}/.{file}.{ended}-0.tmp"), format!(".{ORDER_FILE}.{ended}-12.tmp")];
    let others = [
        format!("{PROJECTS_DIR}/.{file}.{alive}-0.tmp"),
        format!("{PROJECTS_DIR}/.notes.toml.{ended}-0.tmp"),
        format!("{PROJECTS_DIR}/.syncthing.{file}.tmp"),
        format!("{PROJECTS_DIR}/.my-notes.tmp"),
        format!(".{ORDER_FILE}.{alive}-0.tmp"),
        format!(".settings.toml.{ended}-0.tmp"),
    ];
    for name in own.iter().chain(&others) {
        std::fs::write(dir.join(name), b"half").unwrap();
    }
    Projects::load(dir.path()).unwrap();
    let is_there = |name: &String| dir.join(name).exists();
    assert!(!own.iter().any(is_there), "a leftover stays");
    assert!(others.iter().all(is_there), "a file of another program is gone");
}
