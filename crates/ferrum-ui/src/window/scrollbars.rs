//! The panes' scrollbars, their *Scroll to bottom* chips and prompt navigation in the window
//! (`docs/09` §5): the pointer on them, the timer that hides a bar after a scroll, and the
//! daemon's prompts.

use std::hash::Hasher;
use std::time::Duration;

use ferrum_proto::{DaemonMessage, SEARCH_MINOR, SessionId};

use super::{Capture, Notice, WindowView};
use crate::action::{Action, Command, Wake};
use crate::geometry::Point;
use crate::terminal::view::find::Toward;
use crate::terminal::view::prompts::{Jumped, PromptList};
use crate::terminal::view::scrollbar::Grab;
use crate::widgets::{Click, PointerButton};

impl WindowView {
    /// After an event: the bars of the panes that scrolled stay for a while, the ones whose prompt
    /// marks are not known any more ask for them, and the chips are laid out. The marks are asked
    /// for at most once every `terminal.search_refresh_ms`, and never while nothing changes.
    pub(super) fn sync_scrollbars(&mut self, out: &mut Vec<Action>) {
        let can_ask = self.minor >= SEARCH_MINOR && !self.marks_armed;
        let mut scrolled = false;
        for (_, view) in self.panes.views_mut() {
            scrolled |= view.take_scrolled();
            view.lay_out_chip(self.spec.scale, &self.text);
            if view.needs_marks() && can_ask {
                self.marks_armed |= view.ask_prompts(out);
            }
        }
        if can_ask && self.marks_armed {
            let pace = u64::from(self.settings.terminal.search_refresh_ms.get());
            out.push(Action::Wake(Wake::Marks, Duration::from_millis(pace)));
        }
        if scrolled {
            let linger = u64::from(self.settings.chrome.scrollbar_linger_ms.get());
            out.push(Action::Wake(Wake::Scrollbar, Duration::from_millis(linger)));
        }
    }

    /// The timer of the marks fired.
    pub(super) fn refresh_marks(&mut self, out: &mut Vec<Action>) {
        self.marks_armed = false;
        self.sync_scrollbars(out);
    }

    /// The bars' time after the last scroll is over.
    pub(super) fn hide_scrollbars(&mut self, out: &mut Vec<Action>) {
        let mut hidden = false;
        self.panes.views_mut().for_each(|(_, view)| hidden |= view.end_linger());
        if hidden {
            out.push(Action::Redraw);
        }
    }

    /// *Previous / next prompt*, *Scroll to bottom*; `false` for other commands.
    pub(super) fn scroll_command(&mut self, command: Command, out: &mut Vec<Action>) -> bool {
        let toward = match command {
            Command::PromptPrevious => Toward::Older,
            Command::PromptNext => Toward::Newer,
            Command::ScrollToBottom => {
                if let Some(view) = self.focused_view() {
                    view.back_to_live(out);
                }
                return true;
            }
            _ => return false,
        };
        if self.minor < SEARCH_MINOR {
            self.notify(&Notice::PromptsUnsupported);
        } else if let Some(view) = self.focused_view() {
            view.jump_prompt(toward, out);
        }
        true
    }

    /// The daemon's prompts; `None` for other messages, else whether a frame is needed.
    pub(super) fn prompts_listed(
        &mut self,
        message: &DaemonMessage,
        out: &mut Vec<Action>,
    ) -> Option<bool> {
        let DaemonMessage::Prompts {
            session_id,
            request,
            numbering,
            first_line,
            previous,
            next,
            lines,
        } = message
        else {
            return None;
        };
        let list = PromptList {
            request: *request,
            numbering: *numbering,
            first_line: *first_line,
            previous: *previous,
            next: *next,
            lines: lines.as_slice(),
        };
        let jumped = self.panes.view_mut(*session_id)?.prompts_listed(&list, out);
        if jumped == Jumped::NoPrompts {
            self.notify(&Notice::NoPrompts);
        }
        Some(jumped != Jumped::Ignored)
    }

    /// The pointer moved to `point`, or left; `true` when a bar, a chip or the card of an ended
    /// session has it.
    pub(super) fn hover_scrollbars(&mut self, point: Option<Point>, out: &mut Vec<Action>) -> bool {
        let pane = point.and_then(|point| self.pane_at(point));
        let scale = self.spec.scale;
        let (mut changed, mut has_pointer) = (false, self.hover_ended(point, out));
        for (session, view) in self.panes.views_mut() {
            changed |= view.hover_scrollbar(point.filter(|_| pane == Some(session)), scale);
            has_pointer |= view.has_pointer_over();
        }
        if changed {
            out.push(Action::Redraw);
        }
        has_pointer
    }

    /// A press on a bar or a chip; `false` elsewhere.
    pub(super) fn scrollbar_pressed(&mut self, click: Click, out: &mut Vec<Action>) -> bool {
        let scale = self.spec.scale;
        let Some(session) = self.pane_at(click.point) else { return false };
        let _changed = self.hover_scrollbars(Some(click.point), out);
        let Some(view) = self.panes.view_mut(session) else { return false };
        if click.button != PointerButton::Left {
            return view.has_pointer_over(); // the other buttons do nothing there
        }
        let Some(grab) = view.press_scrollbar(click.point, scale, out) else { return false };
        self.capture = Some(match grab {
            Grab::Thumb(grab) => Capture::Scrollbar(session, grab),
            Grab::Chip => Capture::Chip,
        });
        out.push(Action::Redraw);
        true
    }

    /// The thumb of `session` follows the pointer.
    pub(super) fn drag_scrollbar(
        &mut self,
        (session, grab): (SessionId, u32),
        point: Point,
        out: &mut Vec<Action>,
    ) {
        let scale = self.spec.scale;
        if let Some(view) = self.panes.view_mut(session) {
            view.drag_scrollbar(point.y, grab, scale, out);
            out.push(Action::Redraw);
        }
    }

    /// Whether something lies over a part of a pane's text now, so that a row that moves would take
    /// it along. The bars have the whole height of a pane and are painted in every frame; a border
    /// that shakes stays in the padding.
    pub(super) fn covers_text(&self) -> bool {
        self.panes.shown().any(|view| view.chip().is_some())
            || self.search_area().is_some()
            || self.ended_details().is_some()
            || self.set_aside.card.is_some()
            || self.pane_state.drop.is_some()
    }

    /// Where the bars, the chips, the search, the `…` of a pane, the text of a card and the notification of files
    /// set aside are, as a hash: when one moves or goes, what it covered is painted again. With
    /// none of them nothing is hashed.
    pub(super) fn over_panes(&self) -> u64 {
        let mut look = std::hash::DefaultHasher::new();
        for view in self.panes.shown() {
            view.hash_over(self.spec.scale, &mut look);
        }
        if let Some(area) = self.search_area() {
            std::hash::Hash::hash(&area, &mut look);
        }
        if let Some((_, more)) = self.more_button() {
            std::hash::Hash::hash(&more, &mut look);
        }
        if let Some((_, details)) = self.ended_details() {
            std::hash::Hash::hash(&details.rect, &mut look);
        }
        if let Some(card) = &self.set_aside.card {
            std::hash::Hash::hash(card, &mut look);
        }
        look.finish()
    }
}
