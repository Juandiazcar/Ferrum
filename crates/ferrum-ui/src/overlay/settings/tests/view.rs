//! What is in view, and that nothing leaves the panel.

use super::*;

/// What a row says and the list it opens are in view with the control that has the keyboard,
/// wherever on the page the row was.
#[test]
fn what_the_row_says_is_in_view_with_its_control() {
    let shows =
        |user: &User, part: &str| {
            user.panel.controls.elements.iter().any(
                |element| matches!(element, Element::Label { text, .. } if text.contains(part)),
            )
        };
    let taken = KeyEvent::press(Key::Char('t'), Modifiers::CTRL.with(Modifiers::SHIFT));
    let mut user = User::new(&Settings::default());
    user.section(Section::Keybindings);
    // Every row natively; under Miri each takes 20 seconds and runs the same code.
    let rows = if cfg!(miri) { 8 } else { crate::COMMANDS.len() };
    for at in 0..rows {
        if crate::COMMANDS[at].name == "new_session" {
            continue;
        }
        while user.focused() != Some(Id::Shortcut(at)) {
            let _moved = user.press(TAB); // as the user comes to it: the row is at the edge
        }
        let _keep = user.press(ENTER);
        assert!(shows(&user, "Esc cancels."), "{at}");
        let _keep = user.press(Key::Char('x'));
        assert!(shows(&user, "Hold Ctrl"), "{at}");
        let _keep = user.event(&taken);
        assert!(shows(&user, "is used by"), "{at}");
        for id in [Id::UseHere, Id::KeepOther] {
            assert!(user.panel.controls.rect_of(id).is_some(), "{at}: {id:?}");
        }
        let _keep = user.press(ENTER);
    }
}

#[test]
fn a_list_that_opens_is_in_view() {
    let fonts: Vec<String> = (0..40).map(|number| format!("Font {number}")).collect();
    let step = if cfg!(miri) { 250 } else { 50 }; // each takes Miri minutes
    for height in (400..900).step_by(step) {
        let mut user = User { height, ..User::new(&Settings::default()) };
        let installed = Installed { fonts: fonts.clone(), ..Installed::default() };
        user.panel.news(SettingsNews::Installed(installed));
        let font = place("appearance.font_family");
        while user.focused() != Some(Id::List(font)) {
            let _moved = user.press(TAB);
        }
        let _open = user.press(ENTER);
        assert!(user.panel.controls.rect_of(Id::List(font)).is_some());
        assert!(user.panel.controls.rect_of(Id::Pick(font, 2)).is_some(), "at height {height}");
    }
}

/// Nothing of the panel is outside of it, whatever the window.
#[test]
fn everything_is_inside_the_panel() {
    for height in [120, 400, 1200] {
        let mut user = User { height, ..User::new(&Settings::default()) };
        for section in Section::ALL {
            user.section(section);
            let panel = user.panel.rect;
            for element in &user.panel.controls.elements {
                let rect = element.rect();
                assert!(
                    rect.x >= panel.x
                        && rect.right() <= panel.right()
                        && rect.bottom() <= panel.bottom(),
                    "{element:?} in {panel:?}"
                );
            }
            assert!(
                user.panel.controls.elements.iter().any(|e| matches!(e, Element::Label { .. }))
            );
        }
    }
}

/// `docs/09` §10: the focus is visible. Enter uses the path, and the field keeps the keyboard.
#[test]
fn a_path_field_keeps_the_keyboard_after_enter() {
    let file = if cfg!(windows) { r"C:\t\a.toml" } else { "/t/a.toml" };
    for act in [Act::ImportTheme, Act::ExportKeys] {
        let mut user = User::new(&Settings::default());
        let field = Id::Field(button(act));
        user.section(if act == Act::ImportTheme {
            Section::Transfer
        } else {
            Section::Keybindings
        });
        let _keep = user.act(field);
        user.typed(file);
        let _keep = user.press(ENTER);
        assert_eq!(user.requests().len(), 1);
        assert_eq!(user.focused(), Some(field));
        assert_eq!(user.panel.focused_input().map(|input| input.text()), Some(file), "{act:?}");
    }
}
