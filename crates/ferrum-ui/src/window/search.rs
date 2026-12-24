//! Find in scrollback (`FR-TERM-015`, `docs/09` §5): the search bar over the focused pane. The
//! daemon searches (protocol 1.5); each change of the query or of a toggle asks it again, and so
//! does new output, at most once every `terminal.search_refresh_ms`. While the bar is open it has
//! the keyboard; shortcuts with a modifier still run. It closes with `Esc`, its button, or when
//! another pane gets the keyboard.

use std::time::Duration;

use ferrum_proto::{DaemonMessage, SEARCH_MINOR, SessionId};
use ferrum_render::Rect;

use super::{Notice, WindowView};
use crate::action::{Action, Command, Wake};
use crate::geometry::Point;
use crate::input::{Key, KeyEvent, KeyState, Modifiers, NamedKey};
use crate::terminal::view::find::{Answer, Reveal, Summary, Toward};
use crate::text_input::{TextInput, TextOutcome};
use crate::widgets::form::step_of;
use crate::widgets::search_bar::{Part, Place, SearchBar};
use crate::widgets::{Click, PointerButton};

/// Following the output while the bar is open.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
enum Refresh {
    /// The matches are those of the text shown.
    #[default]
    Idle,
    /// The text changed while a search was running: look again after its answer.
    Stale,
    /// The timer for the next search runs.
    Armed,
}

/// The window's search.
#[derive(Debug, Default)]
pub(super) struct Search {
    pub(super) bar: Option<SearchBar>,
    /// The number of the last request.
    request: u64,
    /// The last request has no answer yet, and whether the view scrolls to it.
    waiting: Option<Reveal>,
    refresh: Refresh,
    /// The toggles, kept from one search to the next.
    options: ferrum_proto::SearchOptions,
}

impl WindowView {
    /// Opens the bar over the focused pane, or selects the query of the open one.
    pub(super) fn open_search(&mut self, out: &mut Vec<Action>) {
        let Some(session) = self.model.focused else { return };
        if self.minor < SEARCH_MINOR {
            return self.notify(&Notice::SearchUnsupported);
        }
        let _dropped = self.end_pick(out); // the bar has the keyboard
        self.set_focus(None);
        if let Some(panel) = &mut self.search.bar {
            panel.state.focused = Some(Part::Query);
            panel.input.select_all();
        } else {
            self.search.bar = Some(SearchBar::new(session, self.search.options));
            if let Some(view) = self.panes.view_mut(session) {
                view.start_find();
            }
        }
        self.layout_search();
    }

    /// Closes the bar, forgets its matches and ends the search under way.
    pub(super) fn close_search(&mut self, out: &mut Vec<Action>) {
        self.cancel_search(out);
        let Some(panel) = self.search.bar.take() else { return };
        self.search.refresh = Refresh::Idle;
        if let Some(view) = self.panes.view_mut(panel.session) {
            view.end_find();
        }
    }

    /// Goes on with the search of `old`, the window this one replaces: its matches are asked for
    /// again, for they are of the panes that went.
    pub(super) fn take_search(&mut self, old: &mut Self, out: &mut Vec<Action>) {
        self.search = std::mem::take(&mut old.search);
        let Some(panel) = &self.search.bar else { return };
        if let Some(view) = self.panes.view_mut(panel.session) {
            view.start_find();
        }
        self.find(Reveal::Stay, out);
    }

    /// Tells the daemon that nobody waits for its answer any more: an empty query.
    fn cancel_search(&mut self, out: &mut Vec<Action>) {
        if let Some(panel) = self.search.bar.as_ref().filter(|_| self.search.waiting.is_some()) {
            out.push(Action::Find {
                session: panel.session,
                request: self.search.request,
                query: String::new(),
                options: panel.options,
            });
        }
        self.search.waiting = None;
    }

    /// Closes the bar when its pane lost the keyboard, else lays it out in the pane's place.
    pub(super) fn sync_search(&mut self, out: &mut Vec<Action>) {
        if self.search.bar.as_ref().is_some_and(|panel| Some(panel.session) != self.model.focused) {
            self.close_search(out);
        }
        self.layout_search();
    }

    fn layout_search(&mut self) {
        let Some(panel) = &mut self.search.bar else { return };
        let Some(view) = self.panes.view_mut(panel.session) else { return };
        let chrome = &self.settings.chrome;
        let scale = self.spec.scale;
        let place = Place {
            scale,
            button: scale.px(u32::from(chrome.button_height.get())),
            text: &self.text,
        };
        let margin = scale.px(u32::from(chrome.scrollbar_width.get()));
        panel.layout(view.pane(), u32::from(chrome.search_width.get()), margin, &place);
        view.cover(panel.rect());
    }

    /// Asks the daemon for the matches of the query as it is now; an empty query has none.
    fn find(&mut self, reveal: Reveal, out: &mut Vec<Action>) {
        self.search.refresh = Refresh::Idle;
        if self.search.bar.as_ref().is_some_and(|panel| panel.input.text().is_empty()) {
            self.cancel_search(out);
        }
        let Some(panel) = &mut self.search.bar else { return };
        if panel.input.text().is_empty() {
            if let Some(view) = self.panes.view_mut(panel.session) {
                view.clear_matches();
            }
            panel.set_summary(Summary::Waiting);
        } else {
            self.search.request += 1;
            // The user's change is still to be shown when a refresh overtakes its answer.
            let is_revealing = self.search.waiting == Some(Reveal::Scroll);
            self.search.waiting = Some(if is_revealing { Reveal::Scroll } else { reveal });
            out.push(Action::Find {
                session: panel.session,
                request: self.search.request,
                query: panel.input.text().to_owned(),
                options: panel.options,
            });
        }
        out.push(Action::Redraw);
    }

    /// Another connection: the last request, with no answer yet, is not answered any more.
    pub(super) fn search_again(&mut self, out: &mut Vec<Action>) {
        if self.search.waiting.is_some() {
            self.find(Reveal::Stay, out);
        }
    }

    /// The daemon's matches: shown when they answer the last request.
    pub(super) fn matches_found(&mut self, message: &DaemonMessage, out: &mut Vec<Action>) -> bool {
        let DaemonMessage::Matches { session_id, request, numbering, outcome, matches } = message
        else {
            return false;
        };
        let Some(panel) = &mut self.search.bar else { return false };
        let Some(view) = self.panes.view_mut(*session_id) else { return false };
        if panel.session != *session_id || *request != self.search.request {
            return false;
        }
        let Some(reveal) = self.search.waiting.take() else { return false };
        let answer =
            Answer { numbering: *numbering, outcome: *outcome, matches: matches.as_slice() };
        view.show_matches(&answer, reveal, out);
        panel.set_summary(view.find_summary());
        self.layout_search();
        if self.search.refresh == Refresh::Stale {
            self.arm_refresh(out);
        }
        true
    }

    /// The text of `session` changed: its matches are looked for again soon.
    pub(super) fn text_changed(&mut self, session: SessionId, out: &mut Vec<Action>) {
        let is_searched = self
            .search
            .bar
            .as_ref()
            .is_some_and(|panel| panel.session == session && !panel.input.text().is_empty());
        if !is_searched || self.search.refresh != Refresh::Idle {
            return;
        }
        if self.search.waiting.is_some() {
            self.search.refresh = Refresh::Stale;
        } else {
            self.arm_refresh(out);
        }
    }

    fn arm_refresh(&mut self, out: &mut Vec<Action>) {
        self.search.refresh = Refresh::Armed;
        let after = u64::from(self.settings.terminal.search_refresh_ms.get());
        out.push(Action::Wake(Wake::Search, Duration::from_millis(after)));
    }

    /// The refresh timer fired.
    pub(super) fn refresh_search(&mut self, out: &mut Vec<Action>) {
        if self.search.refresh == Refresh::Armed {
            self.find(Reveal::Stay, out);
        }
    }

    /// The commands of the search; `false` for others.
    pub(super) fn search_command(&mut self, command: Command, out: &mut Vec<Action>) -> bool {
        let part = match command {
            Command::Find => {
                self.open_search(out);
                return true;
            }
            Command::FindNext => Part::Older, // as `Enter`: from the newest match back
            Command::FindPrevious => Part::Newer,
            Command::FindCase => Part::Case,
            Command::FindRegex => Part::Regex,
            _ => return false,
        };
        self.search_part(part, out);
        true
    }

    /// Whether `command` only means something while the bar is open: without it the key is the
    /// program's.
    pub(super) fn is_search_only(&self, command: Command) -> bool {
        self.search.bar.is_none()
            && matches!(
                command,
                Command::FindNext | Command::FindPrevious | Command::FindCase | Command::FindRegex
            )
    }

    /// Does what a control of the bar does.
    fn search_part(&mut self, part: Part, out: &mut Vec<Action>) {
        let Some(panel) = &mut self.search.bar else { return };
        match part {
            Part::Query => panel.state.focused = Some(Part::Query),
            Part::Close => self.close_search(out),
            Part::Older => self.step_search(Toward::Older, out),
            Part::Newer => self.step_search(Toward::Newer, out),
            Part::Case | Part::Regex => {
                let options = &mut panel.options;
                if part == Part::Case {
                    options.is_case_sensitive = !options.is_case_sensitive;
                } else {
                    options.is_regex = !options.is_regex;
                }
                self.search.options = *options;
                self.find(Reveal::Scroll, out);
            }
        }
        out.push(Action::Redraw);
    }

    fn step_search(&mut self, toward: Toward, out: &mut Vec<Action>) {
        let Some(panel) = &mut self.search.bar else { return };
        let Some(view) = self.panes.view_mut(panel.session) else { return };
        view.step_find(toward, out);
        panel.set_summary(view.find_summary());
        self.layout_search();
    }

    /// A key while the bar is open; `false` when it is not, or when the chrome has the keyboard.
    /// Every key is taken: a program never sees what is typed into the panel.
    pub(super) fn search_key(&mut self, event: &KeyEvent<'_>, out: &mut Vec<Action>) -> bool {
        if self.search.bar.is_none() || self.focus.is_some() {
            return false;
        }
        let command = self.keymap.lookup(event);
        if event.state == KeyState::Released
            || command.is_some_and(|command| self.search_command(command, out))
            || self.bar_key(event, out)
        {
            out.push(Action::Redraw);
            return true;
        }
        // A chord (Ctrl, Alt, Cmd) is a shortcut before it is text; `F2` or `Shift+PageUp` is one
        // only when the query has no use for it. Copy acts on the query's selection first.
        let is_chord = !event.modifiers.without(Modifiers::SHIFT).is_empty();
        match command {
            Some(Command::Paste) => {
                out.extend(self.query_input().map(|input| Action::PasteText(input.id())));
            }
            Some(command) if is_chord && command != Command::Copy => self.command(command, out),
            command => {
                if !self.query_key(event, out)
                    && let Some(command) = command
                {
                    self.command(command, out);
                }
            }
        }
        out.push(Action::Redraw);
        true
    }

    /// `Esc`, `Enter`, `Tab`, and `Space` on a button.
    fn bar_key(&mut self, event: &KeyEvent<'_>, out: &mut Vec<Action>) -> bool {
        let Some(panel) = &mut self.search.bar else { return false };
        if panel.input.preedit().is_some() || !event.modifiers.without(Modifiers::SHIFT).is_empty()
        {
            return false;
        }
        let focused = panel.state.focused.unwrap_or(Part::Query);
        match event.key {
            Key::Named(NamedKey::Escape) => {
                self.close_search(out);
                self.held_key = Some(event.key); // its release is the bar's too
            }
            Key::Named(NamedKey::Tab) => panel.step(step_of(event.modifiers)),
            Key::Named(NamedKey::Enter) if focused == Part::Query => {
                let is_back = event.modifiers.contains(Modifiers::SHIFT);
                self.search_part(if is_back { Part::Newer } else { Part::Older }, out);
            }
            Key::Named(NamedKey::Enter) | Key::Char(' ') if focused != Part::Query => {
                self.search_part(focused, out);
                self.held_key = Some(event.key);
            }
            _ => return false,
        }
        true
    }

    /// A key for the query; `false` when it has no use for it.
    fn query_key(&mut self, event: &KeyEvent<'_>, out: &mut Vec<Action>) -> bool {
        let platform = self.platform;
        let Some(panel) = &mut self.search.bar else { return false };
        let before = panel.input.text().to_owned();
        match panel.input.handle_key(event, platform) {
            TextOutcome::Changed => {
                panel.state.focused = Some(Part::Query);
                if panel.input.text() != before {
                    self.find(Reveal::Scroll, out);
                }
            }
            TextOutcome::Copy(text) => {
                let is_cut = panel.input.text() != before;
                out.push(Action::CopyText(text));
                if is_cut {
                    self.find(Reveal::Scroll, out);
                }
            }
            TextOutcome::PasteRequested(input) => out.push(Action::PasteText(input)),
            _ => return false,
        }
        true
    }

    /// Whether the bar has the keyboard.
    pub(super) fn is_searching(&self) -> bool {
        self.search.bar.is_some() && self.focus.is_none()
    }

    /// The query, when it is the text input with the keyboard.
    pub(super) fn query_input(&mut self) -> Option<&mut TextInput> {
        let is_searching = self.is_searching();
        self.search.bar.as_mut().filter(|_| is_searching).map(|panel| &mut panel.input)
    }

    /// Text came into the query from the clipboard or the input method.
    pub(super) fn query_changed(&mut self, out: &mut Vec<Action>) {
        if self.query_input().is_some() {
            self.find(Reveal::Scroll, out);
        }
    }

    /// Where the input method should place its window while the query has the keyboard.
    pub(super) fn query_area(&self) -> Option<Rect> {
        self.search.bar.as_ref().filter(|_| self.focus.is_none()).map(SearchBar::query_rect)
    }

    /// The pointer moved; `true` when it is over the panel.
    pub(super) fn search_hover(&mut self, point: Point, out: &mut Vec<Action>) -> bool {
        let Some(panel) = &mut self.search.bar else { return false };
        let hovered = panel.hit(point);
        if std::mem::replace(&mut panel.state.hovered, hovered) != hovered {
            out.push(Action::Redraw);
        }
        point.is_in(panel.rect())
    }

    /// A button pressed at the bar; `false` elsewhere.
    pub(super) fn search_pressed(&mut self, click: Click, out: &mut Vec<Action>) -> bool {
        let Some(panel) = &mut self.search.bar else { return false };
        if !click.point.is_in(panel.rect()) {
            return false;
        }
        if click.button == PointerButton::Left
            && let Some(part) = panel.hit(click.point)
        {
            panel.state.pressed = Some(part);
            self.search_part(part, out);
        }
        true
    }

    /// The left button went up.
    pub(super) fn search_released(&mut self, out: &mut Vec<Action>) {
        if self.search.bar.as_mut().is_some_and(|panel| panel.state.pressed.take().is_some()) {
            out.push(Action::Redraw);
        }
    }

    /// Where the bar is, while it is open.
    pub(super) fn search_area(&self) -> Option<Rect> {
        self.search.bar.as_ref().map(SearchBar::rect)
    }

    /// What the bar says it found (`None`: no search open).
    pub fn search_label(&self) -> Option<&str> {
        self.search.bar.as_ref().map(SearchBar::label)
    }
}
