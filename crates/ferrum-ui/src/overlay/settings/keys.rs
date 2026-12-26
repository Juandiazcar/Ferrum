//! The keybinding editor (`docs/09` §8 *Keybindings*): every action with its shortcut; choosing
//! one waits for the new keys, and keys another action has are taken from it only when asked.

use ferrum_config::{ActionName, Chord, Rebind};

use crate::action::{Action, COMMANDS, Command, CommandInfo};
use crate::edit::settings::SettingsRequest;
use crate::input::{Key, KeyEvent, KeyState, Modifiers, NamedKey};
use crate::keymap::chord::{self, Captured};
use crate::keymap::default_chord;
use crate::overlay::Ctx;
use crate::strings::settings as text;

use super::lines::{Cell, Face, Line};
use super::{Id, SettingsPanel};
use crate::widgets::form::ButtonLook;

/// Where the change of a shortcut is; a number is a place in [`COMMANDS`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Edit {
    /// Nowhere.
    None,
    /// The next keys are the shortcut of `at`; `was_refused` when keys without a modifier came.
    Capturing { at: usize, was_refused: bool },
    /// `chord` was meant for `at` and is `owner`'s.
    Conflict { at: usize, chord: Chord, owner: Owner },
}

/// Who has a chord that is wanted elsewhere.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Owner {
    /// The action at this place in [`COMMANDS`].
    Action(usize),
    /// The programs in the terminal: it is a control character.
    Programs,
}

/// Whether `chord` is `Ctrl` with a letter, which programs get as a control character (`docs/09`
/// §7 leaves them those; `Ctrl+C` stops a program).
fn is_control(chord: &Chord) -> bool {
    let mut key = chord.key().chars();
    let is_letter = key.next().is_some_and(|ch| ch.is_ascii_alphabetic()) && key.next().is_none();
    is_letter && chord.modifiers() == Chord::CTRL
}

impl SettingsPanel {
    /// Whether the user changed the shortcut of `info`.
    fn is_changed(&self, info: &CommandInfo) -> bool {
        self.bindings.bindings.iter().any(|binding| binding.action.as_str() == info.name)
    }

    /// A key while the new shortcut is awaited.
    pub(super) fn capture(&mut self, event: &KeyEvent<'_>, ctx: &mut Ctx<'_>) {
        let Edit::Capturing { at, .. } = self.shortcut else { return };
        // The key that asked for the capture may still be held.
        if event.state != KeyState::Pressed {
            return;
        }
        let is_bare = event.modifiers == Modifiers::NONE;
        match event.key {
            Key::Named(NamedKey::Escape) if is_bare => self.shortcut = Edit::None,
            Key::Named(NamedKey::Backspace) if is_bare => {
                self.shortcut = Edit::None;
                self.rebind(&[(at, Rebind::Unbound)], ctx);
            }
            _ => match chord::capture(event) {
                Captured::Waiting => {}
                Captured::NeedsModifier => {
                    self.shortcut = Edit::Capturing { at, was_refused: true };
                }
                Captured::Chord(chord) => {
                    let owner = self.keymap.lookup(event);
                    self.claim((at, owner), chord, ctx);
                }
            },
        }
    }

    /// Gives `chord`, whose keys run `owner` now, to the action `at`; when that is another
    /// action, or the programs need the keys, it asks.
    fn claim(&mut self, (at, owner): (usize, Option<Command>), chord: Chord, ctx: &mut Ctx<'_>) {
        let owner = owner.and_then(|owner| COMMANDS.iter().position(|i| i.command == owner));
        let is_new = self.rebind_to(at, chord.clone()) != Rebind::Default && owner != Some(at);
        let owner = match owner {
            Some(owner) if owner != at => Some(Owner::Action(owner)),
            _ => (is_new && is_control(&chord)).then_some(Owner::Programs),
        };
        if let Some(owner) = owner {
            self.shortcut = Edit::Conflict { at, chord, owner };
            self.controls.ui.focused = Some(Id::KeepOther);
            return;
        }
        self.shortcut = Edit::None;
        let to = self.rebind_to(at, chord);
        self.rebind(&[(at, to)], ctx);
    }

    /// What gives `chord` to `at`: its default is no change of the user's.
    fn rebind_to(&self, at: usize, chord: Chord) -> Rebind {
        let default = COMMANDS.get(at).and_then(|info| default_chord(info, self.platform));
        if default.as_ref() == Some(&chord) { Rebind::Default } else { Rebind::To(chord) }
    }

    fn rebind(&mut self, changes: &[(usize, Rebind)], ctx: &mut Ctx<'_>) {
        let named = |(at, to): &(usize, Rebind)| {
            let name = COMMANDS.get(*at)?.name.to_owned();
            Some((ActionName::try_from(name).ok()?, to.clone()))
        };
        let changes: Vec<_> = changes.iter().filter_map(named).collect();
        if let Ok(bindings) = self.bindings.changed(&changes) {
            let settings = self.settings.clone();
            self.adopt(&settings, &bindings);
            ctx.out.push(Action::Settings(SettingsRequest::Rebind(changes)));
        }
    }

    /// A button of the editor.
    pub(super) fn shortcut_act(&mut self, id: Id, ctx: &mut Ctx<'_>) {
        match (id, std::mem::replace(&mut self.shortcut, Edit::None)) {
            (Id::Shortcut(at), _) => {
                self.shortcut = Edit::Capturing { at, was_refused: false };
            }
            (Id::ResetShortcut(at), _) => {
                self.controls.ui.focused = Some(Id::Shortcut(at));
                match COMMANDS.get(at).and_then(|info| default_chord(info, self.platform)) {
                    Some(chord) => {
                        let owner = self.keymap.owner_of(&chord);
                        self.claim((at, owner), chord, ctx);
                    }
                    None => self.rebind(&[(at, Rebind::Default)], ctx),
                }
            }
            (Id::UseHere, Edit::Conflict { at, chord, owner }) => {
                let to = self.rebind_to(at, chord);
                let mut changes = vec![(at, to)];
                if let Owner::Action(owner) = owner {
                    changes.insert(0, (owner, Rebind::Unbound));
                }
                self.rebind(&changes, ctx);
                self.controls.ui.focused = Some(Id::Shortcut(at));
            }
            (_, Edit::Conflict { at, .. }) => self.controls.ui.focused = Some(Id::Shortcut(at)),
            _ => {}
        }
    }

    /// What stands in the way of the shortcut of `info`: a file written by hand can give its keys
    /// to two actions, of which one runs.
    fn shadowed(&self, info: &CommandInfo) -> Option<String> {
        let runs = self.keymap.runs_instead(info.command)?;
        let owner = COMMANDS.iter().position(|other| other.command == runs)?;
        let keys = self.keymap.text_of(info.command, self.platform)?;
        Some(conflict(&keys, owner))
    }

    /// The rows of the actions for which `is_shown` holds of their title and shortcut.
    pub(super) fn shortcut_lines(&self, is_shown: impl Fn(&str) -> bool) -> Vec<Line> {
        let row = |(at, info): (usize, &CommandInfo)| {
            let keys = self.keymap.text_of(info.command, self.platform);
            let words = self.keymap.words_of(info.command, self.platform);
            let is_named = is_shown(info.title)
                || [&keys, &words].into_iter().flatten().any(|name| is_shown(name));
            (is_named && info.is_on(self.platform)).then(|| self.shortcut_line(at, info, keys))
        };
        COMMANDS.iter().enumerate().filter_map(row).collect()
    }

    fn shortcut_line(&self, at: usize, info: &CommandInfo, keys: Option<String>) -> Line {
        let keys = keys.unwrap_or_else(|| text::NOT_SET.to_owned());
        let (mut help, mut error, mut look) = (String::new(), None, ButtonLook::Plain);
        let mut label = keys;
        let mut more = Vec::new();
        match &self.shortcut {
            Edit::Capturing { at: here, was_refused } if *here == at => {
                (label, look) = (text::PRESS_KEYS.to_owned(), ButtonLook::Selected);
                text::PRESS_KEYS_HELP.clone_into(&mut help);
                error = was_refused.then(|| text::NEEDS_MODIFIER.to_owned());
            }
            Edit::Conflict { at: here, chord, owner } if *here == at => {
                let keys = chord::text(chord, self.platform);
                error = Some(match owner {
                    Owner::Action(owner) => conflict(&keys, *owner),
                    Owner::Programs => text::CONTROL_KEYS.replace(text::A, &keys),
                });
                more = vec![
                    Cell::button(Id::KeepOther, text::KEEP_OTHER, ButtonLook::Plain),
                    Cell::button(Id::UseHere, text::USE_HERE, ButtonLook::Plain),
                ];
            }
            _ if self.is_changed(info) => {
                more.push(self.sure_button(Id::ResetShortcut(at), text::RESET, text::RESET_SURE));
            }
            _ => {}
        }
        if error.is_none() && matches!(self.shortcut, Edit::None) {
            error = self.shadowed(info);
        }
        let mut cells = vec![Cell::new(Id::Shortcut(at), Face::Button(label, look))];
        cells.append(&mut more);
        Line::Row { label: info.title.to_owned(), help, error, cells }
    }
}

/// That `keys` are those of the action at `owner`.
fn conflict(keys: &str, owner: usize) -> String {
    let owner = COMMANDS.get(owner).map_or("", |info| info.title);
    text::CONFLICT.replace(text::A, keys).replace(text::B, owner)
}
