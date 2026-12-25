//! Scrolling the history (`docs/09` §5: wheel, Shift+PageUp/Down) and what the daemon's protocol
//! version allows of it; a paste, like a key, comes back to the live screen.

use ferrum_proto::{DaemonMessage, HISTORY_WINDOW_MINOR, Modes};

use super::{TerminalView, changes_rows};
use crate::action::Action;
use crate::geometry::Point;
use crate::input::{
    self, Modifiers, MouseAction, MouseButton, ScrollDirection, encode_alternate_scroll,
};

/// How the daemon answers `Scroll` (`docs/02` §4: additive within a major version).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum HistoryReplies {
    /// `HistoryWindow` with the history's length (protocol 1.2 and later).
    Window,
    /// `Rows(History)`, which never says where the history ends (protocol 1.0 and 1.1).
    Rows,
}

impl TerminalView {
    /// Sets the protocol minor version the daemon and this UI agreed on (its `Welcome`). Below
    /// [`HISTORY_WINDOW_MINOR`] the daemon's history replies never say where the history ends,
    /// so the view stays on the live screen: scrolling would run past the history into blank
    /// rows. From that minor on, `HistoryWindow` bounds the scroll.
    pub fn set_protocol_minor(&mut self, minor: u16) {
        self.history = if minor >= HISTORY_WINDOW_MINOR {
            HistoryReplies::Window
        } else {
            HistoryReplies::Rows
        };
    }

    /// The wheel turned `lines` lines (positive: up, toward the history). Reported to a program
    /// that tracks the mouse, turned into arrow keys on the alternate screen (alternate scroll,
    /// 1007), or scrolls the history.
    pub fn wheel(&mut self, lines: i32, point: Point, modifiers: Modifiers, out: &mut Vec<Action>) {
        let Some(cache) = self.cache.as_mut() else { return };
        let modes = cache.modes();
        let direction = if lines > 0 { ScrollDirection::Up } else { ScrollDirection::Down };
        let count = u16::try_from(lines.unsigned_abs()).unwrap_or(u16::MAX);
        if count == 0 {
            return;
        }
        if input::mouse_tracking(modes.modes).is_some() {
            let button = match direction {
                ScrollDirection::Up => MouseButton::WheelUp,
                ScrollDirection::Down => MouseButton::WheelDown,
            };
            for _ in 0..count {
                self.mouse(MouseAction::Press(button), point, modifiers, out);
            }
            return;
        }
        if modes.modes.contains(Modes::ALT_SCREEN) {
            if modes.modes.contains(Modes::ALTERNATE_SCROLL) {
                self.scratch.clear();
                encode_alternate_scroll(direction, count, modes, &mut self.scratch);
                out.extend(self.input_action());
            }
            return;
        }
        self.scroll_history(i64::from(lines), out);
    }

    /// Scrolls the history by one page up or down (`docs/09` §5, Shift+PageUp/Down).
    pub fn page(&mut self, direction: ScrollDirection, out: &mut Vec<Action>) {
        let Some(cache) = self.cache.as_ref() else { return };
        let page = i64::from(cache.size().rows);
        let lines = match direction {
            ScrollDirection::Up => page,
            ScrollDirection::Down => -page,
        };
        self.scroll_history(lines, out);
    }

    /// Scrolls the history by `lines` (positive: back) when the daemon bounds it.
    pub(super) fn scroll_history(&mut self, lines: i64, out: &mut Vec<Action>) {
        let Some(cache) = self.cache.as_mut() else { return };
        if self.history == HistoryReplies::Rows {
            return;
        }
        let before = cache.offset();
        let offset = match cache.scroll_by(lines, &self.resolver) {
            Ok(offset) => offset,
            Err(error) => {
                // The rows are this cache's own encoding; a failure leaves that row incomplete.
                tracing::warn!(%error, "a screen row did not decode");
                cache.offset()
            }
        };
        if offset != before {
            out.push(Action::Scroll { session: cache.session(), offset });
            self.picked = None;
            self.scrollbar.has_scrolled = true;
            let _changed = self.look_again(); // other text there; every scroll repaints
        }
    }

    /// What a message with rows says about the history: how far it reaches, and that output came
    /// while the view was scrolled back.
    pub(super) fn note_history(&mut self, message: &DaemonMessage) {
        match message {
            DaemonMessage::HistoryWindow { total, .. } => {
                if let Some((numbering, top)) = self.select.top {
                    let first = top.saturating_sub(u64::from(*total));
                    self.scrollbar.set_first_line(numbering, first);
                }
            }
            DaemonMessage::Damage(_) if changes_rows(message) && self.offset() > 0 => {
                self.scrollbar.chip.has_unseen = true;
            }
            _ => {}
        }
    }

    /// Sends pasted bytes (already encoded for the modes, `crate::paste`); like a key, a paste
    /// brings the view back to the live screen.
    pub fn send_paste(&mut self, bytes: Vec<u8>, out: &mut Vec<Action>) {
        let Some(session) = self.session() else { return };
        self.back_to_live(out);
        out.push(Action::Input { session, bytes });
    }

    /// The program's modes, once attached.
    pub fn modes(&self) -> Option<ferrum_proto::TerminalModes> {
        self.cache.as_ref().map(super::ViewportCache::modes)
    }

    /// Scrolls back to the live screen when the view is scrolled.
    pub(crate) fn back_to_live(&mut self, out: &mut Vec<Action>) {
        let Some(cache) = self.cache.as_mut() else { return };
        if cache.offset() > 0 {
            if let Err(error) = cache.scroll_by(i64::MIN, &self.resolver) {
                // The rows are this cache's own encoding; a failure leaves that row incomplete.
                tracing::warn!(%error, "a screen row did not decode");
            }
            out.push(Action::Scroll { session: cache.session(), offset: 0 });
            if self.picked.take().is_some() | self.look_again() {
                out.push(Action::Redraw); // the status bar's target too
            }
        }
    }
}
