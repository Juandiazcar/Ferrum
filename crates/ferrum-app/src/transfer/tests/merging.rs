//! Merge and replace of settings, keybindings and themes.

use super::*;

/// Settings, keybindings and themes need no daemon. A merge keeps what is here.
#[test]
fn a_merge_adds_and_a_replace_takes_the_archives() {
    let a = Home::new("t-1");
    a.write_settings(17.0);
    a.write_config(KEYBINDINGS_FILE, BINDINGS);
    a.write_config("themes/mine.toml", THEME);
    a.write_config("themes/both.toml", THEME);
    let archive = a.export(&[Part::Settings, Part::Themes]);

    let b = Home::new("t-2");
    b.write_settings(21.0);
    let ours = THEME.replace("Ferrum Dark", "Ours");
    b.write_config("themes/both.toml", &ours);
    b.write_config("themes/ours.toml", &ours);
    let theme = |name: &str| fs::read_to_string(b.dirs.config.join(THEMES_DIR).join(name)).ok();
    let _preview = b.opened(5, &archive);
    let TransferOutcome::Imported { backups, .. } = b.import(5, ImportMode::Merge, &[]) else {
        panic!("not merged")
    };
    assert!((b.settings().appearance.font_size.get() - 21.0).abs() < f32::EPSILON);
    assert_eq!(b.keybindings(), a.keybindings(), "missing here: added");
    assert_eq!(theme("both.toml").as_ref(), Some(&ours));
    assert_eq!(theme("mine.toml").as_deref(), Some(THEME));
    let backup = Swap::new(&b.dirs.config, "config", 5).backup_dir();
    assert_eq!(backups, std::slice::from_ref(&backup));
    assert!(backup.join(SETTINGS_FILE).exists(), "the settings file before the merge");

    let _preview = b.opened(6, &archive);
    let outcome = b.import(6, ImportMode::Replace, &[]);
    assert!(matches!(outcome, TransferOutcome::Imported { .. }), "{outcome:?}");
    assert_eq!(b.settings(), a.settings());
    assert_eq!((theme("both.toml").as_deref(), theme("ours.toml")), (Some(THEME), None));
    let backup = Swap::new(&b.dirs.config, "config", 6).backup_dir();
    assert_eq!(fs::read_to_string(backup.join("themes/ours.toml")).unwrap(), ours);
}

/// `docs/09` §8: a chord does one thing. What it does here stays, and the user is told.
#[test]
fn a_merge_leaves_out_the_shortcuts_whose_keys_are_taken_here() {
    let a = Home::new("t-k");
    let more = "[[bindings]]\naction = \"next_session\"\nkeys = \"Ctrl+Alt+U\"\n";
    a.write_config(KEYBINDINGS_FILE, &format!("{BINDINGS}{more}"));
    let archive = a.export(&[Part::Settings]);
    let b = Home::new("t-l");
    let ours = BINDINGS.replace("new_session", "command_palette");
    b.write_config(KEYBINDINGS_FILE, &ours);
    let _preview = b.opened(5, &archive);
    let outcome = b.import(5, ImportMode::Merge, &[]);
    let TransferOutcome::Imported { skipped_shortcuts, .. } = outcome else {
        panic!("{outcome:?}")
    };
    assert_eq!(skipped_shortcuts, 1);
    let kept = fs::read_to_string(b.dirs.config.join(KEYBINDINGS_FILE)).unwrap();
    assert_eq!((kept.matches("T\"").count(), kept.matches("U\"").count()), (1, 1), "{kept}");
    assert!(kept.contains("command_palette"), "{kept}");
}

/// Without a keybindings file here the default chords are what the keys do.
#[test]
fn a_merge_without_a_keybindings_file_here_keeps_the_default_chords() {
    let home = Home::new("t-d");
    let taken = ferrum_ui::COMMANDS.iter().find(|info| info.name == "new_session").unwrap();
    let chord = if cfg!(target_os = "macos") { taken.chord_mac } else { taken.chord };
    let text =
        format!("schema_version = 1\n[[bindings]]\naction = \"zoom_pane\"\nkeys = \"{chord}\"\n");
    let path = home.root.join("all.ferrum");
    fs::write(&path, packed(&[("config/keybindings.toml", &text)])).unwrap();
    for (mode, skipped) in [(ImportMode::Merge, 1), (ImportMode::Replace, 0)] {
        let _preview = home.opened(5 + u64::from(skipped), &path);
        let outcome = home.import(5 + u64::from(skipped), mode, &[]);
        let TransferOutcome::Imported { skipped_shortcuts, .. } = outcome else {
            panic!("{outcome:?}")
        };
        assert_eq!(skipped_shortcuts, skipped, "{mode:?}");
        assert_eq!(home.keybindings().bindings.is_empty(), skipped == 1, "{mode:?}");
    }
}
