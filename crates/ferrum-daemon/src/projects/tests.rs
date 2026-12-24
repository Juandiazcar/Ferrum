//! What a start does with the files a killed daemon left.

use ferrum_testkit::temp::TempDir;

use super::*;

/// `NFR-REL-02`: only half-written files of projects and of their order.
#[test]
fn a_start_removes_the_half_written_files_of_a_killed_daemon_only() {
    let dir = TempDir::new("projects").unwrap();
    let projects = dir.join(PROJECTS_DIR);
    let left_of = |file: PathBuf| store::write_unfinished(&file, b"half").unwrap();
    let project = ProjectId::new_random().file_name();
    let ours = [left_of(projects.join(&project)), left_of(dir.join(ORDER_FILE))];
    let theirs = [
        left_of(projects.join("notes.toml")),
        left_of(projects.join(format!("syncthing.{project}"))),
        left_of(projects.join(ORDER_FILE)),
        left_of(dir.join("settings.toml")),
        left_of(dir.join(&project)),
    ];
    Projects::load(dir.path()).unwrap();
    assert!(!ours.iter().any(|file| file.exists()), "a leftover stays");
    assert!(theirs.iter().all(|file| file.exists()), "a file of another program is gone");
}
