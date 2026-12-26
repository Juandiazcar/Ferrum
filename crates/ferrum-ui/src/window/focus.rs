//! Keyboard focus in the chrome (`docs/09` §10: "focus ring visible for keyboard navigation",
//! "Everything reachable by keyboard; Tab order is logical; `Esc` closes overlays").
//!
//! The terminal has the keyboard until the `focus_chrome` command gives it to the chrome, at its
//! first stop. Then Tab and Shift+Tab walk the stops in reading order (the titlebar's palette
//! button and window controls, the sidebar's projects, sessions and *New project*, then the
//! empty state's buttons, those of ended sessions and those of the notification of files set
//! aside, wrapping), Enter or Space acts on the focused stop as a click does (on
//! macOS Enter renames a focused project or session, `docs/09` §7), the Menu key or `Shift+F10`
//! opens the focused project's or session's menu, and `Esc` or any pointer press gives the keyboard back to
//! the terminal. The focused stop shows the focus ring.

use super::WindowView;
use crate::action::{Action, Command};
use crate::input::{Key, KeyEvent, KeyState, Modifiers, NamedKey};
use crate::widgets::empty::EmptyButton;
use crate::widgets::ended::{EndedCard, EndedId};
use crate::widgets::set_aside::SetAsideCard;
use crate::widgets::sidebar::SidebarRow;
use crate::widgets::titlebar::TitleHit;

/// The function key that, with Shift, opens a context menu (the platforms' convention).
const MENU_FUNCTION_KEY: u8 = 10;

/// A place in the chrome the keyboard can be on.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum FocusStop {
    /// The palette button or a window control.
    Title(TitleHit),
    /// A sidebar row.
    Row(SidebarRow),
    /// A button of the empty state's card (`docs/09` §2).
    Empty(EmptyButton),
    /// A button of an ended session's card (`docs/09` §12).
    Ended(EndedId),
    /// A button of the notification of files set aside (`docs/09` §12).
    SetAside(Command),
}

/// Which way Tab moves the focus.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Step {
    Forward,
    Backward,
}

impl WindowView {
    /// Where the keyboard is in the chrome; `None` while the terminal has it.
    pub fn chrome_focus(&self) -> Option<FocusStop> {
        self.focus
    }

    /// Gives the keyboard to the chrome's first stop.
    pub(super) fn focus_chrome(&mut self) {
        let first = self.stops().next();
        self.set_focus(first);
    }

    /// A key the keymap did not take: the chrome's while it has the keyboard, else the
    /// terminal's.
    pub(super) fn unbound_key(&mut self, event: &KeyEvent<'_>, out: &mut Vec<Action>) {
        if self.focus.is_some() {
            self.chrome_key(event, out);
        } else {
            self.terminal_key(event, out);
        }
    }

    /// A pointer button went down: the pointer takes over, the keyboard goes back to the
    /// terminal and the ring away.
    pub(super) fn pointer_took_over(&mut self, out: &mut Vec<Action>) {
        if self.focus.is_some() {
            self.set_focus(None);
            out.push(Action::Redraw);
        }
    }

    /// A key the keymap did not take while the chrome has the keyboard: Tab and Shift+Tab move,
    /// Enter and Space act, `Esc` returns to the terminal; other keys do nothing.
    fn chrome_key(&mut self, event: &KeyEvent<'_>, out: &mut Vec<Action>) {
        if event.state == KeyState::Released {
            return;
        }
        match event.key {
            Key::Named(NamedKey::Tab) if event.modifiers.contains(Modifiers::SHIFT) => {
                self.step(Step::Backward);
            }
            Key::Named(NamedKey::Tab) => self.step(Step::Forward),
            Key::Named(NamedKey::Enter) if self.rename_focused_row() => {}
            Key::Named(NamedKey::Enter) | Key::Char(' ') => self.activate(out),
            Key::Named(NamedKey::Menu) => self.open_focused_menu(),
            Key::Named(NamedKey::F(MENU_FUNCTION_KEY))
                if event.modifiers.contains(Modifiers::SHIFT) =>
            {
                self.open_focused_menu();
            }
            Key::Named(NamedKey::Escape) => self.set_focus(None),
            _ => return,
        }
        out.push(Action::Redraw);
    }

    /// Moves the keyboard to `stop` (`None`: back to the terminal) and its ring with it.
    pub(super) fn set_focus(&mut self, stop: Option<FocusStop>) {
        self.focus = stop;
        self.titlebar.set_focus(match stop {
            Some(FocusStop::Title(hit)) => Some(hit),
            _ => None,
        });
        self.sidebar.set_focus(match stop {
            Some(FocusStop::Row(row)) => Some(row),
            _ => None,
        });
        self.layers.empty.focused = match stop {
            Some(FocusStop::Empty(button)) => Some(button),
            _ => None,
        };
        self.ended.state.focused = match stop {
            Some(FocusStop::Ended(id)) => Some(id),
            _ => None,
        };
        self.set_aside.state.focused = match stop {
            Some(FocusStop::SetAside(command)) => Some(command),
            _ => None,
        };
    }

    /// The row whose menu the keyboard opens: the focused one, else the shown project's.
    fn menu_row(&self) -> Option<SidebarRow> {
        if let Some(FocusStop::Row(row @ (SidebarRow::Project(_) | SidebarRow::Session(..)))) =
            self.focus
        {
            return Some(row);
        }
        let shown = self.model.shown?;
        let index = self.model.projects.iter().position(|project| project.id == shown);
        index.map(SidebarRow::Project)
    }

    /// Opens the menu of [`menu_row`](Self::menu_row).
    pub(super) fn open_focused_menu(&mut self) {
        if let Some(row) = self.menu_row() {
            self.open_menu_at_row(row);
        }
    }

    /// The stops in Tab order: the titlebar's (when Ferrum draws one), then the sidebar's.
    fn stops(&self) -> impl Iterator<Item = FocusStop> + '_ {
        let title: &[TitleHit] =
            if self.layout.titlebar.height > 0 { self.titlebar.stops() } else { &[] };
        let empty = self.empty_card().map(|(_, buttons)| buttons.map(|(button, _)| button));
        let set_aside = self.set_aside.card.iter();
        title
            .iter()
            .map(|hit| FocusStop::Title(*hit))
            .chain(self.sidebar.stops(&self.model).map(FocusStop::Row))
            .chain(empty.into_iter().flatten().map(FocusStop::Empty))
            .chain(self.ended.shown().flat_map(EndedCard::buttons).map(FocusStop::Ended))
            .chain(set_aside.flat_map(SetAsideCard::buttons).map(FocusStop::SetAside))
    }

    fn step(&mut self, step: Step) {
        let count = self.stops().count();
        if count == 0 {
            return;
        }
        let at = self.focus.and_then(|focus| self.stops().position(|stop| stop == focus));
        let next = match (at, step) {
            (None, _) => 0,
            (Some(at), Step::Forward) => (at + 1) % count,
            (Some(at), Step::Backward) => (at + count - 1) % count,
        };
        let target = self.stops().nth(next);
        self.set_focus(target);
    }

    fn activate(&mut self, out: &mut Vec<Action>) {
        match self.focus {
            Some(FocusStop::Title(hit)) => self.titlebar.activate(hit, out),
            Some(FocusStop::Row(row)) => self.sidebar.click(&self.model, row, out),
            Some(FocusStop::Empty(button)) => self.empty_activate(button, out),
            Some(FocusStop::Ended(id)) => Self::ended_activate(id, out),
            Some(FocusStop::SetAside(command)) => out.push(Action::Command(command)),
            None => {}
        }
    }
}
