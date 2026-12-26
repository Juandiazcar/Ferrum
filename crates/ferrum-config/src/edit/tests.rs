use ferrum_testkit::temp::TempDir;

use super::*;
use crate::settings::FontSize;

fn action(name: &str) -> ActionName {
    ActionName::try_from(name.to_owned()).unwrap()
}

fn profile(name: &str, env: &str) -> Profile {
    let mut profile = Profile::new(name, format!("/bin/{name}"));
    profile.env.insert("A".into(), env.into());
    profile
}

#[test]
fn a_change_is_seen_and_checked_by_the_model() {
    let before = Settings::default();
    let after = before.changed(&[Change::set("appearance.font_size", SettingValue::Float(15.5))]);
    let after = after.unwrap();
    assert_eq!(after.appearance.font_size, FontSize::new(15.5).unwrap());
    let whole = Change::set("appearance.font_size", SettingValue::Int(20));
    assert_eq!(after.changed(&[whole]).unwrap().appearance.font_size.get(), 20.0);
    for bad in [SettingValue::Float(5.0), SettingValue::Text("big".into())] {
        assert!(before.changed(&[Change::set("appearance.font_size", bad)]).is_err());
    }
    assert!(before.changed(&[Change::set("appearance.theme.x", SettingValue::Int(1))]).is_err());
    assert_eq!(after.changed(&[Change::reset("appearance.font_size")]).unwrap(), before);
}

#[test]
fn values_read_as_the_user_writes_them() {
    let changes = [
        Change::set("appearance.line_height", SettingValue::Float(1.1)),
        Change::set("appearance.ligature_fonts", SettingValue::List(vec!["A b".into()])),
        Change::AddProfile(Box::new(profile("zsh", "1=2"))),
    ];
    let settings = Settings::default().changed(&changes).unwrap();
    let values = Values::of(&settings).unwrap();
    for (key, value) in [
        ("appearance.line_height", SettingValue::Float(1.1)),
        ("appearance.ligature_fonts", SettingValue::List(vec!["A b".into()])),
        ("shells.profiles.0.name", SettingValue::Text("zsh".into())),
        ("shells.profiles.0.env", SettingValue::Map(vec![("A".into(), "1=2".into())])),
    ] {
        assert_eq!(values.get(key), Some(value), "{key}");
    }
    assert_eq!(values.get("terminal.clips_dir"), None, "not set");
    assert_eq!(values.get("terminal.copy_on_select"), Some(SettingValue::Bool(false)));
    assert_eq!(values.get("appearance.nothing"), None);
    assert_eq!(values.get("shells.profiles.1.name"), None);
}

#[test]
fn a_patch_keeps_unknown_keys_and_what_others_wrote() {
    let dir = TempDir::new("edit").unwrap();
    let path = dir.path().join("settings.toml");
    let text = "schema_version = 1\nfuture = 7\n[terminal]\nscroll_speed = 9\nnew_key = \"x\"\n";
    std::fs::write(&path, text).unwrap();
    let change = Change::set("terminal.copy_on_select", SettingValue::Bool(true));
    let settings = patch_settings(&path, &[change]).unwrap();
    assert_eq!((settings.terminal.scroll_speed.get(), settings.terminal.copy_on_select), (9, true));
    let table: Table = std::fs::read_to_string(&path).unwrap().parse().unwrap();
    assert_eq!(table["future"].as_integer(), Some(7));
    assert_eq!(table["terminal"]["new_key"].as_str(), Some("x"));
    assert_eq!(table["schema_version"].as_integer(), Some(1));
    assert!(!table.contains_key("appearance"), "only what the user chose is stored");
}

#[test]
fn a_refused_patch_leaves_the_file_as_it_is() {
    let dir = TempDir::new("edit").unwrap();
    let path = dir.path().join("settings.toml");
    let bad = Change::set("terminal.scroll_speed", SettingValue::Int(21));
    assert!(patch_settings(&path, std::slice::from_ref(&bad)).is_err());
    assert!(!path.exists());
    for text in ["schema_version = 1\n", "not toml [", "schema_version = 99\n"] {
        std::fs::write(&path, text).unwrap();
        assert!(patch_settings(&path, std::slice::from_ref(&bad)).is_err());
        assert_eq!(std::fs::read_to_string(&path).unwrap(), text);
    }
}

#[test]
fn shortcuts_are_bound_unbound_and_reset() {
    let dir = TempDir::new("edit").unwrap();
    let path = dir.path().join("keybindings.toml");
    let (none, chord) = (Keybindings::default(), Chord::parse("Ctrl+K").unwrap());
    let to = |to: Rebind| [(action("zoom_pane"), to)];
    let bound = patch_keybindings(&path, &none, &to(Rebind::To(chord.clone()))).unwrap();
    assert_eq!(bound.bindings, [Binding::new(action("zoom_pane"), Some(chord))]);
    let unbound = patch_keybindings(&path, &bound, &to(Rebind::Unbound)).unwrap();
    assert_eq!(unbound.bindings, [Binding::new(action("zoom_pane"), None)], "one entry");
    assert_eq!(unbound.changed(&to(Rebind::Default)).unwrap(), Keybindings::default());
    let reset = patch_keybindings(&path, &unbound, &to(Rebind::Default)).unwrap();
    assert_eq!(reset, Keybindings::default());
}

/// Another program put a profile first in the file: the change finds the one it was made to, and
/// is refused when that one is not there any more. It never lands on another profile.
#[test]
fn a_profile_is_found_by_what_it_was_wherever_it_is() {
    let dir = TempDir::new("edit").unwrap();
    let path = dir.path().join("settings.toml");
    let text = "schema_version = 1\n[[shells.profiles]]\nname = \"nu\"\ncommand = \"nu\"\n\
        [[shells.profiles]]\nname = \"zsh\"\ncommand = \"zsh\"\nnew_key = 1\n";
    std::fs::write(&path, text).unwrap();
    let (nu, zsh) = (Profile::new("nu", "nu"), Profile::new("zsh", "zsh"));
    let command = |was: &Profile| Change::EditProfile {
        was: Box::new(was.clone()),
        key: "command".into(),
        value: Some(SettingValue::Text("/bin/zsh".into())),
    };
    let after = patch_settings(&path, &[command(&zsh)]).unwrap();
    assert_eq!(after.shells.profiles, [nu.clone(), Profile::new("zsh", "/bin/zsh")]);
    let text = std::fs::read_to_string(&path).unwrap();
    assert!(text.contains("new_key = 1"), "unknown keys stay: {text}");
    for stale in [
        command(&zsh),
        Change::RemoveProfile(Box::new(zsh)),
        Change::AddProfile(Box::new(nu.clone())),
    ] {
        let refused = patch_settings(&path, &[stale]);
        assert!(matches!(refused, Err(ConfigError::Changed)), "{refused:?}");
    }
    assert_eq!(std::fs::read_to_string(&path).unwrap(), text, "the file is as it was");
    let gone = Change::RemoveProfile(Box::new(Profile::new("zsh", "/bin/zsh")));
    assert_eq!(patch_settings(&path, &[gone]).unwrap().shells.profiles, [nu]);
}

#[test]
fn a_list_is_replaced_only_as_it_was_seen() {
    let dir = TempDir::new("edit").unwrap();
    let path = dir.path().join("settings.toml");
    let key = "appearance.ligature_fonts";
    let fonts = |names: &[&str]| {
        Some(SettingValue::List(names.iter().map(|name| (*name).to_owned()).collect()))
    };
    let replace = |was, value| [Change::Replace { key: key.into(), was, value }];
    patch_settings(&path, &replace(fonts(&[]), fonts(&["A"]))).unwrap();
    let stale = patch_settings(&path, &replace(fonts(&[]), fonts(&["B"])));
    assert!(matches!(stale, Err(ConfigError::Changed)), "{stale:?}");
    let after = patch_settings(&path, &replace(fonts(&["A"]), fonts(&["A", "B"]))).unwrap();
    assert_eq!(after.appearance.ligature_fonts, ["A", "B"]);
}

/// A reset and an import replace the shortcuts, not the file: one of a newer Ferrum is left as
/// it is, and so is one that changed meanwhile.
#[test]
fn all_shortcuts_are_replaced_only_as_they_were_seen() {
    let dir = TempDir::new("edit").unwrap();
    let path = dir.path().join("keybindings.toml");
    let (none, chord) = (Keybindings::default(), Chord::parse("Ctrl+K").unwrap());
    let one = none.changed(&[(action("zoom_pane"), Rebind::To(chord))]).unwrap();
    std::fs::write(&path, "schema_version = 1\nfuture = 7\n").unwrap();
    assert_eq!(replace_keybindings(&path, &none, &one).unwrap(), one);
    assert!(std::fs::read_to_string(&path).unwrap().contains("future = 7"));
    for stale in [
        replace_keybindings(&path, &none, &none),
        patch_keybindings(&path, &none, &[(action("copy"), Rebind::Unbound)]),
    ] {
        assert!(matches!(stale, Err(ConfigError::Changed)), "{stale:?}");
    }
    let newer = "schema_version = 99\nnew = 1\n";
    std::fs::write(&path, newer).unwrap();
    assert!(matches!(replace_keybindings(&path, &none, &one), Err(ConfigError::TooNew { .. })));
    assert_eq!(std::fs::read_to_string(&path).unwrap(), newer);
}

/// Two Ferrums (here two threads: the lock is of the open file) change the files at once: every
/// change that was accepted is there, and one that had to wait too long was refused.
#[test]
fn no_change_of_two_writers_at_once_is_lost() {
    const ROUNDS: i64 = if cfg!(miri) { 4 } else { 40 }; // each takes Miri 20 seconds
    let dir = TempDir::new("edit").unwrap();
    let (settings, keys) = (dir.path().join("settings.toml"), dir.path().join("keybindings.toml"));
    let start = std::sync::Barrier::new(2);
    let write = |writer: &str, name: &str, chord: &str| {
        let _both = start.wait();
        for round in 0..ROUNDS {
            let change = [Change::set(format!("{writer}.{round}"), SettingValue::Int(round))];
            while let Err(error) = patch_settings(&settings, &change) {
                assert!(error.is_busy(), "{error:?}");
            }
        }
        // The shortcuts are compared: a stale writer is refused, reads them and tries again.
        let to = [(action(name), Rebind::To(Chord::parse(chord).unwrap()))];
        let mut was = Keybindings::default();
        while let Err(error) = patch_keybindings(&keys, &was, &to) {
            assert!(matches!(error, ConfigError::Changed) || error.is_busy(), "{error:?}");
            was = store::load(&keys, &KEYBINDINGS_SCHEMA).unwrap().value;
        }
    };
    std::thread::scope(|scope| {
        scope.spawn(|| write("one", "copy", "Ctrl+K"));
        write("two", "zoom_pane", "Ctrl+J");
    });
    let now: Table = std::fs::read_to_string(&settings).unwrap().parse().unwrap();
    for writer in ["one", "two"] {
        let kept = |round: &i64| path::get(&now, &format!("{writer}.{round}")).is_some();
        assert!((0..ROUNDS).all(|round| kept(&round)), "{writer}");
    }
    let bound: Keybindings = store::load(&keys, &KEYBINDINGS_SCHEMA).unwrap().value;
    assert_eq!(bound.bindings.len(), 2);
}

/// While an import replaces the files, a change is refused at once, not lost in it.
#[test]
fn a_change_is_refused_while_an_import_holds_the_files() {
    let dir = TempDir::new("edit").unwrap();
    let path = dir.path().join("settings.toml");
    let held = swap::lock(dir.path(), CONFIG_PART, Duration::ZERO).unwrap().unwrap();
    let change = [Change::set("appearance.font_size", SettingValue::Int(20))];
    assert!(patch_settings(&path, &change).unwrap_err().is_busy());
    assert!(!path.exists());
    drop(held);
    assert_eq!(patch_settings(&path, &change).unwrap().appearance.font_size.get(), 20.0);
}

#[test]
fn a_file_that_would_not_load_is_not_written() {
    let dir = TempDir::new("edit-refused").unwrap();
    let path = dir.path().join("settings.toml");
    // A structure written as an array of its fields: `toml` itself takes it.
    let list = "schema_version = 1\nupdates = []\n";
    std::fs::write(&path, list).unwrap();
    assert!(Settings::read(&path).is_err());
    let change = Change::set("appearance.font_size", SettingValue::Int(20));
    assert!(patch_settings(&path, &[change]).is_err());
    assert_eq!(std::fs::read_to_string(&path).unwrap(), list);
}
