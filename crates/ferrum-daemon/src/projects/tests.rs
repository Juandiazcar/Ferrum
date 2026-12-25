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

#[test]
fn project_files_are_listed_by_name() {
    let dir = TempDir::new("projects").unwrap();
    // Not made in that order; a directory of twelve files is not listed in it by chance.
    let names = [7, 2, 11, 5, 0, 9, 3, 10, 1, 8, 4, 6].map(|number| format!("{number:02}.toml"));
    for name in &names {
        std::fs::write(dir.join(name), "").unwrap();
    }
    let mut expected = names.map(|name| dir.join(&name));
    expected.sort();
    assert_eq!(project_files(dir.path()).unwrap(), expected);
}

/// Those the order file does not name come after the others, by name and, of one name, by id.
#[test]
fn projects_without_a_place_are_loaded_by_name() {
    let dir = TempDir::new("projects").unwrap();
    let ids: [ProjectId; 9] = std::array::from_fn(|number| {
        let name = format!("00000000-0000-4000-8000-00000000000{number}.toml");
        ProjectId::from_file_name(&name).unwrap()
    });
    let names = ["b", "a", "b", "c", "b", "a", "z", "b", "y"];
    for (id, name) in ids.into_iter().zip(names).rev() {
        let mut parts = Project::new(id, vec![std::env::temp_dir()]).unwrap().into_parts();
        parts.name = name.to_owned();
        let project = Project::try_from(parts).unwrap();
        store::save(&dir.join(PROJECTS_DIR).join(id.file_name()), &project, &PROJECT_SCHEMA)
            .unwrap();
    }
    std::fs::write(dir.join(ORDER_FILE), order_text(vec![ids[6], ids[8]])).unwrap();
    let loaded = Projects::load(dir.path()).unwrap();
    assert_eq!(loaded.order(), [6, 8, 1, 5, 0, 2, 4, 7, 3].map(|number| ids[number]));
}
