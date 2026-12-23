//! What is in view, and that nothing leaves the panel.

use super::*;

#[test]
fn a_list_that_opens_is_in_view() {
    let fonts: Vec<String> = (0..40).map(|number| format!("Font {number}")).collect();
    for height in (400..900).step_by(50) {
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
