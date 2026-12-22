//! Where text goes that is not the terminal's: the input with the keyboard in an overlay or a
//! rename takes the input method's text and the clipboard it asked for, and an overlay with no
//! input keeps the input method from the terminal under it.

use super::WindowView;
use crate::action::Action;
use crate::overlay::Reply;
use crate::text_input::{InputId, TextInput};

/// What an input method did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Ime {
    /// It composes text.
    Preedit,
    /// It typed text.
    Commit,
}

impl WindowView {
    /// Whether an overlay, a rename, the search bar or the picking of a link has the keyboard: what
    /// comes on its own (a program's request, a late paste) opens nothing over it.
    pub(super) fn is_busy(&self) -> bool {
        self.layers.overlay.is_some()
            || self.sidebar.renaming().is_some()
            || self.is_searching()
            || self.terminal().is_some_and(|view| view.picked_target().is_some())
    }

    /// The input method's composition, or the text it `typed`, while an overlay is open with no
    /// text input: it is not for the terminal under it. `false` when none is.
    pub(super) fn overlay_ime(&mut self, typed: Ime, out: &mut Vec<Action>) -> bool {
        if self.layers.overlay.is_none() || self.ime_input().is_some() {
            return false;
        }
        self.with_overlay(out, |overlay, _| match typed {
            Ime::Commit => overlay.typed(),
            Ime::Preedit => {
                overlay.composing();
                Reply::Keep
            }
        })
    }

    /// The text input that takes the IME's text: the overlay's, else a rename's, else the search query.
    pub(super) fn ime_input(&mut self) -> Option<&mut TextInput> {
        if self.layers.overlay.is_some() {
            return self.layers.overlay.as_mut()?.input();
        }
        if self.sidebar.renaming().is_some() {
            return self.sidebar.rename_input();
        }
        self.query_input()
    }

    /// The input method or the clipboard changed the text of [`ime_input`](Self::ime_input):
    /// the search looks for the new one.
    pub(super) fn input_changed(&mut self, out: &mut Vec<Action>) {
        if self.layers.overlay.is_none() && self.sidebar.renaming().is_none() {
            self.query_changed(out);
        }
    }

    /// Pastes `text` (the clipboard, asked for by [`Action::PasteText`]) into the text input
    /// `asked`, as one line; when it has not the keyboard any more nothing happens.
    pub fn paste_text(&mut self, asked: InputId, text: &str, out: &mut Vec<Action>) {
        if self.ime_input().is_none_or(|input| input.id() != asked) {
            return tracing::debug!("the input that asked for the clipboard is gone");
        }
        match self.layers.overlay.as_mut() {
            Some(overlay) => overlay.paste(text),
            None => match self.ime_input() {
                Some(input) => {
                    input.paste(text);
                    self.input_changed(out);
                }
                None => return,
            },
        }
        self.layout_overlay();
        out.push(Action::Redraw);
    }
}
