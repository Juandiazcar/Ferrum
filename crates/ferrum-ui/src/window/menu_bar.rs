//! What the menu bar of the system (macOS, `docs/11` §3) does in the window. Its items act on
//! what has the keyboard: a text input, else the focused pane.

use ferrum_proto::ClipboardTarget;

use super::{PassThrough, WindowView};
use crate::action::Action;
use crate::input::{Key, KeyEvent, Modifiers};
use crate::keymap::Keymap;
use crate::layout::Platform;
use crate::terminal::TerminalView;

/// An item of the *Edit* menu.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Edit {
    /// Copies the selection.
    Copy,
    /// Pastes the clipboard.
    Paste,
    /// Selects the text of the input; a pane has no such thing.
    SelectAll,
}

impl Edit {
    /// The text inputs' key for it, with the platform's modifier.
    fn key(self) -> Key {
        Key::Char(match self {
            Self::Copy => 'c',
            Self::Paste => 'v',
            Self::SelectAll => 'a',
        })
    }
}

impl WindowView {
    /// Whether `edit` has something to act on.
    pub fn can_edit(&mut self, edit: Edit) -> bool {
        if let Some(input) = self.ime_input() {
            return edit != Edit::Copy || input.selection().is_some();
        }
        let pane = self.terminal().filter(|_| self.layers.overlay.is_none());
        pane.is_some_and(|pane| match edit {
            Edit::Copy => TerminalView::has_selection(pane),
            Edit::Paste => true,
            Edit::SelectAll => false,
        })
    }

    /// Does `edit`, if it can.
    pub fn edit(&mut self, edit: Edit, out: &mut Vec<Action>) {
        if !self.can_edit(edit) {
            return;
        }
        if self.ime_input().is_some() {
            let modifiers = match self.platform {
                Platform::Mac => Modifiers::SUPER,
                Platform::Other => Modifiers::CTRL,
            };
            return self.key(&KeyEvent::press(edit.key(), modifiers), out);
        }
        match edit {
            Edit::Copy => {
                let _copied = self.copy(ClipboardTarget::Clipboard, out);
            }
            Edit::Paste => self.paste_board(ClipboardTarget::Clipboard, out),
            Edit::SelectAll => {}
        }
    }

    /// Whether every key is for the window, so that a menu bar must take none: in pass-through they
    /// are the program's (`docs/09` §7), and a shortcut being chosen is any key. With a dialog open
    /// no program gets keys.
    pub fn takes_every_key(&self) -> bool {
        self.is_capturing_keys()
            || self.pass_through == PassThrough::On && self.layers.overlay.is_none()
    }

    /// The shortcuts in force.
    pub fn keymap(&self) -> &Keymap {
        &self.keymap
    }
}

#[cfg(test)]
#[path = "menu_bar_tests.rs"]
mod tests;
