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

fn theme(name: &str) -> String {
    let mut theme = builtin_theme("Nord").unwrap();
    theme.meta.name = name.into();
    store::to_toml_string(&theme, &ferrum_config::THEME_SCHEMA).unwrap()
}

#[test]
fn the_themes_list_the_built_in_ones_first() {
    let dir = TempDir::new("catalog").unwrap();
    let themes = dir.join(THEMES_DIR);
    std::fs::create_dir_all(&themes).unwrap();
    std::fs::write(themes.join("a.toml"), theme("Aqua")).unwrap();
    std::fs::write(themes.join("b.toml"), theme("Nord")).unwrap();
    let mut news = news(run(dir.path(), SettingsChore::Themes));
    let Some(SettingsNews::Themes(themes)) = news.pop() else { panic!("themes") };
    let names: Vec<&str> = themes.iter().map(|theme| theme.name.as_str()).collect();
    assert_eq!(names[..builtin_themes().len()], builtin_themes());
    assert_eq!(names[builtin_themes().len()..], ["Aqua"], "a built-in name is not listed twice");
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
