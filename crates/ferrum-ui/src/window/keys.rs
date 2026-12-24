//! Keys in the window: the overlay's, the rename's or the search's input first, then the keymap, then the
//! chrome or the terminal; and the shortcuts' commands that are the window's own.

use super::{PassThrough, WindowView};
use crate::action::{Action, Command};
use crate::geometry::Point;
use crate::input::{Key, KeyEvent, KeyState, Modifiers, NamedKey, ScrollDirection};
use crate::layout::SidebarMode;
use crate::terminal::TerminalView;

impl WindowView {
    pub(super) fn key(&mut self, event: &KeyEvent<'_>, out: &mut Vec<Action>) {
        self.pane_input(event.state, out);
        if event.state == KeyState::Pressed {
            self.clear_notice(out);
        }
        if self.is_held(event) {
            return;
        }
        if self.overlay_key(event, out)
            || self.rename_key(event, out)
            || self.search_key(event, out)
        {
            return;
        }
        let command = self.keymap.lookup(event).filter(|command| !self.is_idle(*command));
        if self.pick_key(event, command, out) {
            return;
        }
        if self.pass_through == PassThrough::On && command != Some(Command::PassThrough) {
            return self.terminal_key(event, out);
        }
        match command {
            Some(command) => {
                self.command(command, out);
                out.push(Action::Redraw);
            }
            None if self.smart_key(event, out) => {}
            None => self.unbound_key(event, out),
        }
    }

    /// Whether `event` is still the press of a key the window took (smart copy, a link opened by
    /// `Enter`): its repeats and its release never reach the program.
    fn is_held(&mut self, event: &KeyEvent<'_>) -> bool {
        if self.held_key != Some(event.key) {
            return false;
        }
        if event.state != KeyState::Repeated {
            self.held_key = None;
        }
        event.state != KeyState::Pressed
    }

    /// Whether `command` has nothing to act on, so its key is the program's: a search bar's with no
    /// bar open, *Scroll to bottom* on the live screen, *Restart* while the program runs,
    /// those of the notification of files set aside while there is none.
    fn is_idle(&self, command: Command) -> bool {
        match command {
            Command::ScrollToBottom => self.terminal().is_none_or(|view| view.offset() == 0),
            Command::RestartSession => !self.is_focused_ended(),
            Command::OpenBackupFolder | Command::DismissNotice => self.set_aside.card.is_none(),
            command => self.is_search_only(command),
        }
    }

    /// Runs the command of a shortcut, or of a menu of the system.
    pub fn command(&mut self, command: Command, out: &mut Vec<Action>) {
        match command {
            command if self.sidebar_command(command, out) => {}
            command if self.pane_command(command, out) => {}
            command if self.search_command(command, out) => {}
            command if self.scroll_command(command, out) => {}
            Command::PassThrough => {
                self.pass_through = match self.pass_through {
                    PassThrough::On => PassThrough::Off,
                    PassThrough::Off => PassThrough::On,
                };
            }
            Command::ScrollPageUp => self.page(ScrollDirection::Up, out),
            Command::ScrollPageDown => self.page(ScrollDirection::Down, out),
            Command::WindowMenu => {
                // At the pointer, else at the titlebar's origin (keyboard: `docs/09` §1.1).
                let origin = Point::new(self.layout.titlebar.x, self.layout.titlebar.bottom());
                out.push(Action::WindowMenu(self.pointer.unwrap_or(origin)));
            }
            Command::MinimizeWindow => out.push(Action::Minimize),
            Command::MaximizeWindow => out.push(Action::ToggleMaximize),
            Command::CloseWindow => out.push(Action::CloseWindow),
            Command::FocusChrome => self.focus_chrome(),
            Command::ToggleSidebar => self.toggle_sidebar(),
            Command::ZoomPane => self.zoom_pane(out),
            Command::Copy => {
                let _copied = self.copy(ferrum_proto::ClipboardTarget::Clipboard, out);
            }
            Command::OpenLink => self.pick_link(),
            Command::RestartSession => self.restart_focused(out),
            Command::EditProfile => out.extend(self.model.focused.map(Action::EditProfile)),
            Command::Paste => self.paste_board(ferrum_proto::ClipboardTarget::Clipboard, out),
            command => out.push(Action::Command(command)),
        }
    }

    /// Collapses the sidebar to the rail or expands it (`docs/09` §1).
    fn toggle_sidebar(&mut self) {
        self.spec.sidebar = match self.spec.sidebar {
            SidebarMode::Rail => SidebarMode::Expanded(self.settings.sidebar_width),
            SidebarMode::Expanded(_) => SidebarMode::Rail,
        };
        self.relayout();
    }

    /// A key for the focused pane's program.
    pub(super) fn terminal_key(&mut self, event: &KeyEvent<'_>, out: &mut Vec<Action>) {
        if let Some(view) = self.focused_view() {
            view.key(event, out);
        }
    }

    fn page(&mut self, direction: ScrollDirection, out: &mut Vec<Action>) {
        if let Some(view) = self.focused_view() {
            view.page(direction, out);
        }
    }

    /// *Open link*: picks the focused pane's last visible link, then the ones before it.
    fn pick_link(&mut self) {
        if !self.focused_view().is_some_and(TerminalView::pick_link) {
            self.notify(&super::Notice::NoLink);
        }
    }

    /// A key while a link is picked: `Enter` opens it, `Esc` cancels, and any other key ends the
    /// picking and goes on (*Open link* itself moves it). `true` when the key was taken.
    fn pick_key(
        &mut self,
        event: &KeyEvent<'_>,
        command: Option<Command>,
        out: &mut Vec<Action>,
    ) -> bool {
        let is_modifier = matches!(event.key, Key::Named(key) if key.is_modifier());
        if event.state == KeyState::Released || is_modifier || command == Some(Command::OpenLink) {
            return false;
        }
        let Some(session) = self.model.focused else { return false };
        let Some(link) = self.end_pick(out) else { return false };
        match event.key {
            _ if event.modifiers != Modifiers::NONE => return false,
            Key::Named(NamedKey::Enter) => out.push(Action::OpenLink { session, link }),
            Key::Named(NamedKey::Escape) => {}
            _ => return false,
        }
        self.held_key = Some(event.key);
        true
    }

    /// Ends the picking of a link; the link, if one was picked.
    pub(super) fn end_pick(&mut self, out: &mut Vec<Action>) -> Option<crate::terminal::Link> {
        let link = self.focused_view()?.end_pick()?;
        out.push(Action::Redraw);
        Some(link)
    }
}
