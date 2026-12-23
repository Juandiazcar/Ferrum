//! The chores on files.

use ferrum_testkit::temp::TempDir;

use super::*;

fn news(answers: Vec<SettingsAnswer>) -> Vec<SettingsNews> {
    let news = |answer| match answer {
        SettingsAnswer::News(news) => Some(news),
        _ => None,
    };
    answers.into_iter().filter_map(news).collect()
}

/// A file from a newer version is left alone, and the change is told not to be stored.
#[test]
fn a_file_of_a_newer_version_is_not_changed() {
    let dir = TempDir::new("newer").unwrap();
    let file = dir.join(SETTINGS_FILE);
    std::fs::write(&file, "schema_version = 99\n").unwrap();
    let change = Change::reset("appearance.theme");
    let answers = news(run(dir.path(), SettingsChore::Change(vec![change])));
    assert_eq!(answers, [SettingsNews::NotSaved]);
    assert_eq!(std::fs::read_to_string(&file).unwrap(), "schema_version = 99\n");
}

/// A reset leaves a file of a newer version alone (`docs/02` §8).
#[test]
fn a_reset_never_replaces_the_shortcuts_of_a_newer_version() {
    let dir = TempDir::new("newer-keys").unwrap();
    let file = dir.join(KEYBINDINGS_FILE);
    let newer = "schema_version = 99\nnew = 1\n";
    std::fs::write(&file, newer).unwrap();
    let chore = SettingsChore::ResetKeys(Keybindings::default());
    assert_eq!(news(run(dir.path(), chore)), [SettingsNews::NotSaved]);
    assert_eq!(std::fs::read_to_string(&file).unwrap(), newer);
}
