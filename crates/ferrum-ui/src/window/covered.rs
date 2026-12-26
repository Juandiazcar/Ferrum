//! Dialogs under other ones. What the user began in a dialog is not lost when *Quit* asks its
//! question or the menu bar opens the settings over it: it comes back when they close. Answers
//! that come meanwhile (a picker, an export, the settings' files) find it there.

use std::mem::discriminant;

use super::{Layers, WindowView};
use crate::overlay::{Overlay, SettingsPanel};

impl WindowView {
    /// Puts `overlay` on top. A dialog that is open goes under it, unless it is of the same kind;
    /// a menu, a picker or the quick switch goes away.
    pub(super) fn cover(&mut self, overlay: Overlay) {
        let kind = discriminant(&overlay);
        let covered = &mut self.layers.covered;
        covered.extend(self.layers.overlay.take().filter(|open| !open.closes_outside()));
        covered.retain(|dialog| discriminant(dialog) != kind);
        self.layers.repaint_all = true;
        self.layers.overlay = Some(overlay);
    }

    /// Closes the overlay on top; the dialog under it, if any, is there again.
    pub(super) fn close_overlay(&mut self) {
        if self.layers.overlay.take().is_some() {
            self.layers.repaint_all = true;
            self.layers.overlay = self.layers.covered.pop();
            if let Some(Overlay::Confirm(dialog)) = &mut self.layers.overlay {
                dialog.ask_anew(); // the key that closed the other one, pressed twice, is no answer
            }
            self.layout_overlay();
        }
    }

    /// Closes the overlays that `is_over` picks, wherever they are.
    pub(super) fn close_where(&mut self, is_over: impl Fn(&Overlay) -> bool) {
        self.layers.covered.retain(|dialog| !is_over(dialog));
        if self.layers.overlay.as_ref().is_some_and(is_over) {
            self.close_overlay();
        }
    }

    /// Every overlay, the one on top first.
    pub(super) fn overlays(&mut self) -> impl Iterator<Item = &mut Overlay> {
        self.layers.overlays()
    }

    /// The settings, if they are open, on top again.
    pub(super) fn uncover_settings(&mut self) -> bool {
        let is_settings = |overlay: &Overlay| matches!(overlay, Overlay::Settings(_));
        if self.layers.overlay.as_ref().is_some_and(is_settings) {
            return true;
        }
        let covered = self.layers.covered.iter().position(is_settings);
        let Some(at) = covered else { return false };
        let settings = self.layers.covered.remove(at);
        self.open(settings);
        true
    }
}

impl Layers {
    fn overlays(&mut self) -> impl Iterator<Item = &mut Overlay> {
        self.overlay.iter_mut().chain(&mut self.covered)
    }

    /// The settings, if they are open, also under a question.
    pub(super) fn settings_panel(&mut self) -> Option<&mut SettingsPanel> {
        self.overlays().find_map(|overlay| match overlay {
            Overlay::Settings(panel) => Some(&mut **panel),
            _ => None,
        })
    }
}

#[cfg(test)]
#[path = "covered_tests.rs"]
mod tests;
