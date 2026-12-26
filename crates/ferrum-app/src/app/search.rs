//! Search, prompt navigation and the working directory of the focused session (WP-12, protocol
//! 1.5): the window's questions go to the daemon, and its timers (the search's refresh, the
//! scrollbar's end) are armed only while one is asked for (`NFR-PERF-06`).

use std::time::Instant;

use ferrum_proto::{ClientMessage, SEARCH_MINOR, Text};
use ferrum_ui::{Action, Wake, WindowView};

use super::App;
use super::projects::Pending;
use crate::ipc::Visibility;
use crate::window::AppWindow;

impl App {
    /// Runs the actions of the search and the scrollbar; others are returned.
    pub(super) fn search_action(&mut self, action: Action) -> Option<Action> {
        match action {
            Action::Find { session, request, query, options } => {
                let query = Text::new(query);
                self.send(&ClientMessage::Find { session_id: session, request, query, options });
            }
            Action::ListPrompts { session, request, line } => {
                self.send(&ClientMessage::ListPrompts { session_id: session, request, line });
            }
            Action::Wake(wake, delay) => {
                let is_hidden = |window: &AppWindow| window.visibility == Visibility::Hidden;
                if wake == Wake::Spinner && self.window.as_ref().is_some_and(is_hidden) {
                    // `pace_dots` asks for it when the window is shown.
                } else if let Some(at) = self.pending.wake_at(wake) {
                    *at = Some(Instant::now() + delay);
                }
            }
            other => return Some(other),
        }
        None
    }

    /// The sidebar's running dots rest while the window is hidden, which can keep the keyboard (a
    /// locked screen, another desktop): nobody sees them (`NFR-PERF-06`).
    pub(super) fn pace_dots(&mut self, seen: Visibility) {
        match (seen, &mut self.window) {
            (Visibility::Visible, Some(window)) => {
                window.view.wake(Wake::Spinner, &mut self.actions);
            }
            _ => self.pending.spinner_at = None,
        }
    }

    /// The focused session got the keyboard: a daemon that can looks up its working directory
    /// again, which its shell may not report (`docs/11` §2).
    pub(super) fn refresh_cwd(&mut self) {
        if let Some(session_id) = self.focused
            && self.protocol_minor.is_some_and(|minor| minor >= SEARCH_MINOR)
        {
            self.send(&ClientMessage::RefreshCwd { session_id });
        }
    }
}

/// The wake-ups of [`Action::Wake`] due at `now`: each is consumed and given to the window, if
/// there is one, with its actions going to `actions`; `true` when one fired.
pub(super) fn wake_window(
    pending: &mut Pending,
    mut view: Option<&mut WindowView>,
    now: Instant,
    actions: &mut Vec<Action>,
) -> bool {
    let mut fired = false;
    for wake in [Wake::Search, Wake::Marks, Wake::Scrollbar, Wake::Bell, Wake::Spinner] {
        let Some(at) = pending.wake_at(wake) else { continue };
        if at.take_if(|at| *at <= now).is_none() {
            continue;
        }
        fired = true;
        if let Some(view) = view.as_deref_mut() {
            view.wake(wake, actions);
        }
    }
    fired
}
