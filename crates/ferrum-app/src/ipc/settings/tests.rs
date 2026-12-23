//! The chores on files.

use ferrum_testkit::temp::TempDir;

use super::*;

const ALACRITTY: &str = "[colors.primary]\nbackground = \"#101010\"\nforeground = \"#e0e0e0\"\n";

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

#[test]
fn an_imported_theme_is_stored_and_listed() {
    let dir = TempDir::new("import-theme").unwrap();
    let file = dir.join("Mine.toml");
    std::fs::write(&file, theme("Mine")).unwrap();
    let answers = news(run(dir.path(), SettingsChore::ImportTheme(file)));
    let [SettingsNews::Themes(themes), SettingsNews::ThemesImported(names)] = answers.as_slice()
    else {
        panic!("{answers:?}")
    };
    assert_eq!(names, &["Mine"]);
    assert!(themes.iter().any(|theme| theme.name == "Mine"));
    let found = run(dir.path(), SettingsChore::FindTheme("Mine".into()));
    assert!(
        matches!(found.as_slice(), [SettingsAnswer::Theme(theme)] if theme.meta.name == "Mine")
    );
}

#[test]
fn files_that_cannot_be_used_are_told_apart() {
    let dir = TempDir::new("bad-files").unwrap();
    let import = |path: PathBuf| news(run(dir.path(), SettingsChore::ImportTheme(path)));
    assert_eq!(import(dir.join("none.toml")), [SettingsNews::Unreadable]);
    assert_eq!(import(dir.path().to_owned()), [SettingsNews::Unreadable], "a folder");
    let partial = dir.join("partial.toml");
    std::fs::write(&partial, ALACRITTY).unwrap();
    assert!(matches!(import(partial).as_slice(), [SettingsNews::ThemeRefused(_)]));
    let large = dir.join("large.toml");
    std::fs::write(&large, vec![b'#'; MAX_THEME_BYTES + 10]).unwrap();
    assert!(matches!(import(large).as_slice(), [SettingsNews::ThemeRefused(_)]));
    let keys = dir.join("keys.toml");
    for text in ["[[bindings]]\naction = \"Bad Name\"\n", "{}", "x = 1\n"] {
        std::fs::write(&keys, text).unwrap();
        let answers =
            news(run(dir.path(), SettingsChore::ImportKeys(Keybindings::default(), keys.clone())));
        assert_eq!(answers, [SettingsNews::KeysInvalid], "{text}");
    }
    assert!(!dir.join(KEYBINDINGS_FILE).exists(), "the shortcuts here are untouched");
}

/// A pipe has no end: reading it would hold the thread that serves the daemon.
#[cfg(unix)]
#[test]
fn a_device_is_not_read() {
    let dir = TempDir::new("device").unwrap();
    let chore = SettingsChore::ImportTheme("/dev/zero".into());
    assert_eq!(news(run(dir.path(), chore)), [SettingsNews::Unreadable]);
}

#[test]
fn an_export_replaces_nothing() {
    let (dir, folder) = (TempDir::new("keys").unwrap(), TempDir::new("keys-out").unwrap());
    let export = |folder: PathBuf| {
        news(run(dir.path(), SettingsChore::ExportKeys(folder, Keybindings::default())))
    };
    std::fs::write(folder.join(KEYBINDINGS_FILE), "mine").unwrap();
    assert_eq!(export(folder.path().to_owned()), [SettingsNews::KeysExported]);
    assert_eq!(std::fs::read_to_string(folder.join(KEYBINDINGS_FILE)).unwrap(), "mine");
    assert!(folder.join("keybindings-2.toml").is_file());
    assert_eq!(export(folder.join("gone")), [SettingsNews::NotWritten]);
    assert!(!folder.join("gone").exists());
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

/// Every way to write the shortcuts leaves a file of a newer version alone (`docs/02` §8).
#[test]
fn a_reset_or_an_import_never_replaces_the_shortcuts_of_a_newer_version() {
    let dir = TempDir::new("newer-keys").unwrap();
    let (file, wanted) = (dir.join(KEYBINDINGS_FILE), dir.join("wanted.toml"));
    let newer = "schema_version = 99\nnew = 1\n";
    std::fs::write(&file, newer).unwrap();
    std::fs::write(&wanted, "schema_version = 1\n").unwrap();
    let none = Keybindings::default;
    for chore in [SettingsChore::ResetKeys(none()), SettingsChore::ImportKeys(none(), wanted)] {
        assert_eq!(news(run(dir.path(), chore)), [SettingsNews::NotSaved]);
        assert_eq!(std::fs::read_to_string(&file).unwrap(), newer);
    }
}

/// `docs/09` §8 "conflict detection; import/export".
#[test]
fn an_import_leaves_out_the_keys_another_action_has() {
    let dir = TempDir::new("twice").unwrap();
    let wanted = dir.join("wanted.toml");
    let text = "schema_version = 1\n[[bindings]]\naction = \"zoom_pane\"\nkeys = \"Ctrl+Alt+F9\"\n\
        [[bindings]]\naction = \"find\"\nkeys = \"Alt+Ctrl+F9\"\n";
    std::fs::write(&wanted, text).unwrap();
    let chore = SettingsChore::ImportKeys(Keybindings::default(), wanted);
    let mut answers = run(dir.path(), chore).into_iter();
    let Some(SettingsAnswer::Files(files)) = answers.next() else { panic!("the files") };
    let names: Vec<_> = files.keys.unwrap().bindings.into_iter().map(|b| b.action).collect();
    assert_eq!(names, [ActionName::try_from("zoom_pane".to_owned()).unwrap()]);
    assert_eq!(news(answers.collect()), [SettingsNews::KeysImported(1)]);
}
