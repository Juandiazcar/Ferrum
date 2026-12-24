//! What the window follows for its keys: the shortcuts, and whether Option acts as Alt (macOS,
//! `docs/11` §3). `winit` is told too, for the system composes accents from the keys it gets:
//! `Option+e` would wait for a letter instead of being `Alt+e`.

use ferrum_config::{Keybindings, OptionAsAlt, Settings};
use ferrum_ui::Keymap;
use ferrum_ui::layout::Platform;

use super::AppWindow;

impl AppWindow {
    /// Follows changed settings and shortcuts.
    pub(crate) fn follow(&mut self, settings: &Settings, bindings: &Keybindings) {
        self.option_as_alt = settings.terminal.option_as_alt;
        self.shortcuts = Keymap::new(Platform::current(), bindings);
        self.follow_option();
    }

    /// Which Option keys act as Alt now: a new shortcut is taken as pressed, Option included.
    pub(super) fn option(&self) -> OptionAsAlt {
        if self.view.is_capturing_keys() { OptionAsAlt::Both } else { self.option_as_alt }
    }

    #[cfg(target_os = "macos")]
    pub(super) fn follow_option(&self) {
        use winit::platform::macos::WindowExtMacOS as _;
        self.window.set_option_as_alt(native(self.option()));
    }

    #[cfg(not(target_os = "macos"))]
    #[allow(clippy::unused_self, reason = "there is no Option key")]
    pub(super) fn follow_option(&self) {}
}

#[cfg(target_os = "macos")]
fn native(option: OptionAsAlt) -> winit::platform::macos::OptionAsAlt {
    use winit::platform::macos::OptionAsAlt as Native;
    match option {
        OptionAsAlt::Left => Native::OnlyLeft,
        OptionAsAlt::Right => Native::OnlyRight,
        OptionAsAlt::Both => Native::Both,
        _ => Native::None,
    }
}

#[cfg(all(test, target_os = "macos"))]
mod tests {
    use winit::platform::macos::OptionAsAlt as Native;

    use super::*;

    #[test]
    fn the_system_composes_with_the_option_keys_that_are_not_alt() {
        let pairs = [
            (OptionAsAlt::None, Native::None),
            (OptionAsAlt::Left, Native::OnlyLeft),
            (OptionAsAlt::Right, Native::OnlyRight),
            (OptionAsAlt::Both, Native::Both),
        ];
        for (setting, expected) in pairs {
            assert_eq!(native(setting), expected);
        }
    }
}
