//! Shortcuts captured, in conflict, marked, reset and replaced.

use super::*;

#[test]
fn a_shortcut_is_captured_and_a_conflict_asks() {
    let mut user = User::new(&Settings::default());
    user.section(Section::Keybindings);
    let at = |name| crate::COMMANDS.iter().position(|info| info.name == name).unwrap();
    let (zoom, new) = (at("zoom_pane"), at("new_session"));
    let _keep = user.act(Id::Shortcut(zoom));
    let _keep = user.press(Key::Char('x'));
    assert!(user.says(text::NEEDS_MODIFIER) && user.panel.is_capturing());
    let taken = KeyEvent::press(Key::Char('t'), Modifiers::CTRL.with(Modifiers::SHIFT));
    let _keep = user.event(&taken);
    assert!(user.says("Ctrl+Shift+T is used by"), "docs/09 §8: conflict detection");
    assert_eq!(user.requests(), [], "nothing changed yet");
    let _keep = user.act(Id::KeepOther);
    assert_eq!(user.focused(), Some(Id::Shortcut(zoom)));
    let _keep = user.press(ENTER);
    let _keep = user.event(&taken);
    let _keep = user.act(Id::UseHere);
    let Some(SettingsRequest::Rebind(changes)) = user.requests().pop() else { panic!() };
    let changes: Vec<_> = changes.iter().map(|(name, to)| (name.as_str(), to)).collect();
    let chord = Rebind::To(ferrum_config::Chord::parse("Ctrl+Shift+t").unwrap());
    let names =
        |changes: &[(&str, &Rebind)]| changes.iter().map(|c| c.0.to_owned()).collect::<Vec<_>>();
    assert_eq!(names(&changes), ["new_session", "zoom_pane"]);
    assert_eq!(changes[0].1, &Rebind::Unbound);
    assert!(matches!(changes[1].1, Rebind::To(_)), "{chord:?}");
    let owner = |user: &User| user.panel.keymap.lookup(&taken);
    assert_eq!(owner(&user), Some(crate::Command::ZoomPane));
    let _sure = user.act(Id::ResetShortcut(new));
    let _keep = user.act(Id::ResetShortcut(new));
    assert!(user.says("is used by"), "a default another action has now asks too");
    let _keep = user.act(Id::UseHere);
    assert_eq!(owner(&user), Some(crate::Command::NewSession));
    let Some(SettingsRequest::Rebind(changes)) = user.requests().pop() else { panic!() };
    assert_eq!(changes[1].1, Rebind::Default, "a default is stored as no change");
    let _keep = user.act(Id::Shortcut(new));
    let _keep = user.press(Key::Named(NamedKey::Backspace));
    assert_eq!(owner(&user), None);
}

/// Keys that run a command by another way than its own shortcut: a symbol typed with Shift, and
/// the key at the same place of a US keyboard.
#[test]
fn keys_that_already_run_a_command_ask_whatever_the_layout() {
    let at = |name| crate::COMMANDS.iter().position(|info| info.name == name).unwrap();
    let mods = Modifiers::CTRL.with(Modifiers::SHIFT);
    let cyrillic = KeyEvent { base: Some('t'), ..KeyEvent::typed("Т", mods) };
    for (event, owner) in
        [(KeyEvent::press(Key::Char('='), mods), "Font bigger"), (cyrillic, "New session")]
    {
        let mut user = User::new(&Settings::default());
        user.section(Section::Keybindings);
        let _keep = user.act(Id::Shortcut(at("zoom_pane")));
        let _keep = user.event(&event);
        assert!(user.says(&format!("is used by \\\"{owner}\\\"")), "{owner}");
        assert_eq!(user.requests(), []);
        let _keep = user.act(Id::UseHere);
        assert_eq!(user.panel.keymap.lookup(&event), Some(crate::Command::ZoomPane));
    }
}

/// `Ctrl+C` stops a program: giving it to a command is asked about (`docs/09` §7).
#[test]
fn a_control_character_is_taken_from_the_programs_only_when_asked() {
    let mut user = User::new(&Settings::default());
    user.section(Section::Keybindings);
    let zoom = crate::COMMANDS.iter().position(|info| info.name == "zoom_pane").unwrap();
    let ctrl_c = KeyEvent::press(Key::Char('c'), Modifiers::CTRL);
    let _keep = user.act(Id::Shortcut(zoom));
    let _keep = user.event(&ctrl_c);
    assert!(user.says("Programs in the terminal use Ctrl+C"));
    assert_eq!(user.requests(), []);
    let _keep = user.act(Id::UseHere);
    assert_eq!(user.panel.keymap.lookup(&ctrl_c), Some(crate::Command::ZoomPane));
    let quick = crate::COMMANDS.iter().position(|info| info.name == "quick_switch").unwrap();
    let _keep = user.act(Id::Shortcut(quick));
    let _keep = user.event(&KeyEvent::press(Key::Char('p'), Modifiers::CTRL));
    assert!(!user.says("Programs in the terminal use"), "its default (docs/09 §7)");
}

/// A `keybindings.toml` written by hand can name the same keys twice; one action gets them.
#[test]
fn a_shortcut_that_runs_another_action_is_marked() {
    let mut bindings = Keybindings::default();
    let zoom = ferrum_config::ActionName::try_from("zoom_pane".to_owned()).unwrap();
    let chord = ferrum_config::Chord::parse("Ctrl+Shift+T");
    bindings.bindings = vec![ferrum_config::Binding::new(zoom, chord)];
    let mut user = User::new(&Settings::default());
    user.panel.refresh(&Settings::default(), &bindings);
    user.section(Section::Keybindings);
    assert!(user.says("Ctrl+Shift+T is used by \\\"New session\\\""));
}

/// Everything that takes away what the user made asks for a second press.
#[test]
fn shortcuts_are_reset_or_replaced_only_at_a_second_press() {
    let file = PathBuf::from(if cfg!(windows) { r"C:\t\k.toml" } else { "/t/k.toml" });
    let mut user = User::new(&Settings::default());
    user.section(Section::Keybindings);
    let (reset, import) = (button(Act::ResetKeys), button(Act::ImportKeys));
    user.panel.paths.push((import, file.to_str().unwrap().to_owned()));
    for (row, sure, request) in [
        (reset, text::RESET_SURE, SettingsRequest::ResetKeys),
        (import, text::IMPORT_SURE, SettingsRequest::ImportKeys(file)),
    ] {
        let _keep = user.act(Id::Button(row));
        assert_eq!(user.requests(), []);
        assert!(user.says(sure));
        let _keep = user.act(Id::Button(row));
        assert_eq!(user.requests(), [request]);
    }
}

/// Enter in the path field presses the button of its row: it asks too, and again once the path is
/// another one.
#[test]
fn enter_in_the_path_field_asks_before_it_replaces_the_shortcuts() {
    let (file, more) = (if cfg!(windows) { r"C:\t\k" } else { "/t/k" }, ".toml");
    let mut user = User::new(&Settings::default());
    user.section(Section::Keybindings);
    let _keep = user.act(Id::Field(button(Act::ImportKeys)));
    user.typed(file);
    let _keep = user.press(ENTER);
    assert_eq!(user.requests(), [], "asks first");
    assert!(user.says(text::IMPORT_SURE));
    let _keep = user.press(Key::Named(NamedKey::End));
    user.typed(more);
    let _keep = user.press(ENTER);
    assert_eq!(user.requests(), [], "another path: asks again");
    let _keep = user.press(ENTER);
    let path = PathBuf::from(format!("{file}{more}"));
    assert_eq!(user.requests(), [SettingsRequest::ImportKeys(path)]);
}

/// macOS has no window menu: its row would be a shortcut for nothing.
#[test]
fn a_command_that_does_nothing_on_the_platform_has_no_row() {
    for (platform, is_listed) in [(Platform::Other, true), (Platform::Mac, false)] {
        let mut user = User::on(platform, &Settings::default());
        user.section(Section::Keybindings);
        assert_eq!(user.says(crate::strings::WINDOW_MENU), is_listed, "{platform:?}");
        assert!(user.says(crate::strings::ZOOM_PANE));
    }
}

/// macOS shows a shortcut in signs; a person can only type its words.
#[test]
fn a_shortcut_is_found_by_its_words_and_by_its_signs() {
    for query in ["shift+cmd+enter", "Cmd+Shift+Enter", "Enter+Shift+Cmd", "cmd+enter", "⇧⌘↩"]
    {
        let mut user = User::on(Platform::Mac, &Settings::default());
        user.typed(query);
        assert!(user.says(crate::strings::ZOOM_PANE) && user.says("⇧⌘↩"), "{query}");
        assert!(!user.says("Shift+Cmd+Enter"));
    }
    let mut user = User::new(&Settings::default());
    user.typed("shift+ctrl+z");
    assert!(user.says(crate::strings::ZOOM_PANE) && !user.says(crate::strings::HIDE_PANE));
    let mut user = User::new(&Settings::default());
    user.typed("ctrl++");
    assert!(!user.says(crate::strings::ZOOM_PANE), "a plus is a key too");
}
