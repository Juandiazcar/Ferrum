//! Several windows of the one process (`FR-UI-018`: "a window shows one project at a time;
//! multiple windows may show different projects"). They share the connection, the IPC thread, the
//! glyph cache, the daemon's state, the settings and the theme (`docs/03` §2, `docs/02` §5).
//!
//! One window is *in hand*: its state is in the fields of [`App`], which work on it. The others
//! are [`Parked`] and trade places with it for the time something concerns them. The window with
//! the keyboard is the one in hand between events.
//!
//! No project is shown by two windows, so no session is: each has one size, one pane that gets
//! its frames and one window that rings, asks and reports the focus for it. A project that
//! another window shows is brought to the front there.

use std::path::Path;
use std::time::Instant;

use ferrum_config::{OpenProjectIn, WindowState};
use ferrum_proto::{ProjectId, SessionId};
use ferrum_ui::terminal::WindowFocus;
use ferrum_ui::{Action, UiEvent};
use winit::event::WindowEvent;
use winit::event_loop::ActiveEventLoop;
use winit::window::WindowId;

use super::{App, clipboard, projects, transfer};
use crate::ipc::Visibility;
use crate::window::AppWindow;

/// How far a new window opens from the one it was opened in, in physical pixels both ways, so
/// that it does not cover it.
const CASCADE: i32 = 48;

/// A window that is not in hand: what the fields of the same names in [`App`] hold for the one
/// that is.
pub(super) struct Parked {
    /// `None`: it is created once the event loop can ([`App::settle_windows`]).
    pub(super) window: Option<AppWindow>,
    pub(super) number: u32,
    pub(super) is_closed: bool,
    pub(super) window_state: WindowState,
    pub(super) shown: Option<ProjectId>,
    pub(super) focused: Option<SessionId>,
    branch: Option<String>,
    pub(super) pending: projects::Pending,
    pub(super) transfer: transfer::Transfer,
    pub(super) actions: Vec<Action>,
    pub(super) next_blink: Option<Instant>,
    clip: clipboard::Clip,
}

impl App {
    /// The window in hand and the parked one at `index` trade places.
    pub(super) fn trade(&mut self, index: usize) {
        use std::mem::swap;
        let Some(other) = self.others.get_mut(index) else { return };
        swap(&mut self.window, &mut other.window);
        swap(&mut self.number, &mut other.number);
        swap(&mut self.is_closed, &mut other.is_closed);
        swap(&mut self.window_state, &mut other.window_state);
        swap(&mut self.shown, &mut other.shown);
        swap(&mut self.focused, &mut other.focused);
        swap(&mut self.extras.branch, &mut other.branch);
        swap(&mut self.pending, &mut other.pending);
        swap(&mut self.transfer, &mut other.transfer);
        swap(&mut self.actions, &mut other.actions);
        swap(&mut self.next_blink, &mut other.next_blink);
        swap(&mut self.clip, &mut other.clip);
    }

    /// Runs `run` with the parked window at `index` in hand.
    pub(super) fn with_parked<T>(&mut self, index: usize, run: impl FnOnce(&mut Self) -> T) -> T {
        self.trade(index);
        let result = run(self);
        self.trade(index);
        result
    }

    /// Runs `run` with each window in hand, the one that is now first.
    pub(super) fn each_window(&mut self, run: &mut dyn FnMut(&mut Self)) {
        run(self);
        for index in 0..self.others.len() {
            self.with_parked(index, &mut *run);
        }
    }

    /// Runs `run` with the window in hand that shows the project of `session`; with none, the
    /// one that is now.
    pub(super) fn in_window_of(&mut self, session: SessionId, run: impl FnOnce(&mut Self)) {
        let project = self.state.project_of(session).filter(|project| self.shown != Some(*project));
        match project.and_then(|project| self.parked_with(project)) {
            Some(index) => self.with_parked(index, run),
            None => run(self),
        }
    }

    /// The parked window that shows `project`.
    pub(super) fn parked_with(&self, project: ProjectId) -> Option<usize> {
        self.others.iter().position(|other| other.shown == Some(project))
    }

    /// The parked window with the system's `id`.
    pub(super) fn parked_by_id(&self, id: WindowId) -> Option<usize> {
        self.others.iter().position(|other| is_window(other.window.as_ref(), id))
    }

    /// Hands `event` to the system's window `id`; `false` when no window is it.
    pub(super) fn deliver(&mut self, id: WindowId, event: &WindowEvent) -> bool {
        if is_window(self.window.as_ref(), id) {
            self.own_event(event);
        } else if let Some(index) = self.parked_by_id(id) {
            if *event == WindowEvent::Focused(true) {
                self.trade(index); // the window with the keyboard is the one in hand
                self.own_event(event);
            } else {
                self.with_parked(index, |app| app.own_event(event));
            }
        } else {
            return false;
        }
        true
    }

    /// Hands each window the paths dropped on it in this turn.
    pub(super) fn take_all_drops(&mut self) {
        self.each_window(&mut Self::take_drops);
    }

    /// The branch of `dir` was read, for the windows whose focused session is there; a reply for
    /// a session no longer focused is stale.
    pub(super) fn branch_read(&mut self, dir: &Path, branch: Option<&String>) {
        self.each_window(&mut |app| {
            let current = app.focused.and_then(|session| app.state.branch_dir(session));
            if current.is_some_and(|current| current == dir) {
                app.extras.branch = branch.cloned();
                app.refresh_model();
            }
        });
    }

    /// Whether another window's pane shows `session`: it stays attached for that one.
    pub(super) fn is_in_other_pane(&self, session: SessionId) -> bool {
        let shows = |window: &AppWindow| window.view.pane_view(session).is_some();
        self.others.iter().any(|other| other.window.as_ref().is_some_and(shows))
    }

    /// Whether [`Self::go_to`] shows `project` in this window.
    pub(super) fn opens_here(&self, project: ProjectId) -> bool {
        let wants_new = self.settings.window.open_project_in == OpenProjectIn::NewWindow
            && self.shown.is_some()
            && !self.ending.is_leaving;
        self.shown == Some(project) || (!wants_new && self.parked_with(project).is_none())
    }

    /// [`Self::go_to`] by the user's choice, which this window and the one that shows it are part
    /// of: what either asked for before does not take the focus from it.
    pub(super) fn go_to_chosen(&mut self, project: ProjectId, show: impl FnOnce(&mut Self)) {
        self.user_chose();
        self.go_to(project, |app| {
            app.user_chose();
            show(app);
        });
    }

    /// Runs `show`, which shows `project`, in the window that shows it already, else where
    /// `window.open_project_in` says: in this one, or in a new one unless this one shows none.
    pub(super) fn go_to(&mut self, project: ProjectId, show: impl FnOnce(&mut Self)) {
        if self.opens_here(project) {
            return show(self);
        }
        let index = match self.parked_with(project) {
            Some(index) => index,
            None => self.park_new(),
        };
        self.with_parked(index, |app| {
            show(app);
            app.refresh_model();
            if let Some(window) = &app.window {
                window.raise();
            }
        });
    }

    /// Focuses `session` in the window of its project ([`Self::go_to`]).
    pub(super) fn go_to_session(&mut self, session: SessionId) {
        match self.state.project_of(session) {
            Some(project) => self.go_to(project, |app| app.focus(session)),
            None => self.focus(session),
        }
    }

    /// *New window*: with the project shown last that no window shows now, else the first such
    /// one; with none when every project is shown. It starts no session: nobody chose a project.
    pub(super) fn new_window(&mut self) {
        if self.ending.is_leaving {
            return;
        }
        let project = self.recent_projects().chain(self.state.project_ids()).find(|project| {
            self.state.has_project(*project)
                && self.shown != Some(*project)
                && self.parked_with(*project).is_none()
        });
        let index = self.park_new();
        self.with_parked(index, |app| {
            app.shown = project;
            if app.state.is_synced {
                app.ensure_session();
            }
        });
    }

    /// Parks a window without a project, beside the one in hand and of its size; returns where.
    fn park_new(&mut self) -> usize {
        self.last_number = self.last_number.saturating_add(1);
        let place = self.window.as_ref().and_then(|window| window.window.outer_position().ok());
        let mut window_state = self.window_state.clone();
        window_state.position = place
            .map(|at| (at.x.saturating_add(CASCADE), at.y.saturating_add(CASCADE)))
            .or(window_state.position);
        self.others.push(Parked {
            window: None,
            number: self.last_number,
            is_closed: false,
            window_state,
            shown: None,
            focused: None,
            branch: None,
            pending: projects::Pending::of_new_window(),
            transfer: transfer::Transfer::default(),
            actions: Vec::new(),
            next_blink: None,
            clip: clipboard::Clip::default(),
        });
        self.others.len() - 1
    }

    /// Whether no other window stays open.
    pub(super) fn is_last_window(&self) -> bool {
        self.others.iter().all(|other| other.is_closed)
    }

    /// Creates the windows that were asked for, makes them again after a change of the titlebar
    /// and lets the closed ones go; the app ends with the last one.
    pub(super) fn settle_windows(&mut self, event_loop: &ActiveEventLoop) {
        self.settle_titlebar(event_loop);
        let mut has_changed = false;
        for index in 0..self.others.len() {
            has_changed |= self.with_parked(index, |app| {
                let is_wanted = app.window.is_none() && !app.is_closed;
                if is_wanted {
                    app.open_window(event_loop);
                }
                is_wanted
            });
        }
        if self.is_closed {
            let Some(open) = self.others.iter().position(|other| !other.is_closed) else {
                return event_loop.exit();
            };
            self.trade(open);
        }
        if self.drop_closed() || has_changed {
            self.tell_visibility();
        }
        self.share_images();
    }

    /// Lets the parked windows that closed go; whether there were any.
    pub(super) fn drop_closed(&mut self) -> bool {
        let before = self.others.len();
        while let Some(index) = self.others.iter().position(|other| other.is_closed) {
            self.with_parked(index, |app| {
                app.leave_transfer();
                app.leave_panes();
            });
            drop(self.others.swap_remove(index));
        }
        self.others.len() < before
    }

    /// Makes the windows again when the titlebar's style changed: a window's frame cannot change
    /// on every platform. A new one takes over what is open and the sizes of the old one.
    fn settle_titlebar(&mut self, event_loop: &ActiveEventLoop) {
        if !self.can_renew_windows() || self.waits_for_frames(event_loop) {
            return;
        }
        self.settling.needs_window = false;
        if !self.options.native_titlebar {
            self.each_window(&mut |app| app.renew_window(event_loop));
            if let Some(window) = &self.window {
                window.raise(); // the one with the keyboard keeps it
            }
        }
    }

    /// Whether the windows have to be made again and can be now. While the daemon is away nothing
    /// could fill a new one: the text and the projects shown frozen would be lost.
    pub(super) fn can_renew_windows(&self) -> bool {
        self.settling.needs_window && !self.state.is_frozen
    }

    fn renew_window(&mut self, event_loop: &ActiveEventLoop) {
        let Some(mut old) = self.window.take() else { return };
        self.open_window(event_loop);
        if let Some(new) = &mut self.window {
            new.view.take_over(&mut old.view, &mut self.actions);
        }
        self.refresh_model();
    }

    /// The window in hand goes and the app stays: its programs lose the focus, and the daemon
    /// sends their frames no more.
    fn leave_panes(&mut self) {
        if let Some(window) = &mut self.window {
            window.view.handle(&UiEvent::Focus(WindowFocus::Unfocused), &mut self.actions);
        }
        (self.shown, self.focused) = (None, None);
        self.refresh_model();
        if let Some(window) = &mut self.window
            && let Err(error) = window.view.prepare(&self.glyphs, &mut self.actions)
        {
            tracing::warn!(%error, "a closed window cannot be laid out");
        }
        self.run_own_actions();
    }

    /// The memory is sampled while a window can be seen.
    pub(super) fn tell_visibility(&self) {
        let is_seen = |window: &AppWindow| window.visibility == Visibility::Visible;
        let mut windows = self.others.iter().filter_map(|other| other.window.as_ref());
        let is_any = self.window.as_ref().is_some_and(is_seen) || windows.any(is_seen);
        self.ipc.set_visibility(if is_any { Visibility::Visible } else { Visibility::Hidden });
    }

    /// The deadlines of every window, of sessions that are to end, of the test script and of the
    /// return of freed memory.
    pub(super) fn timers(&self) -> impl Iterator<Item = Instant> {
        let own = timers_of(self.window.as_ref(), &self.pending, self.next_blink);
        let parked =
            |other: &Parked| timers_of(other.window.as_ref(), &other.pending, other.next_blink);
        let script = self.script.as_ref().and_then(|script| script.resume_at);
        let all = own.chain(self.others.iter().flat_map(parked));
        all.chain(script).chain(self.ending.again_at).chain(self.release.deadline())
    }

    /// Whether a window has something to do.
    pub(super) fn has_actions(&self) -> bool {
        !self.actions.is_empty() || self.others.iter().any(|other| !other.actions.is_empty())
    }
}

/// The wake-ups armed for a window: the cursor blink (only while the cursor blinks in a focused
/// window), the sidebar tooltip's delay, a frame waiting for a free buffer, the window's animation
/// step, a selection drag's auto-scroll step, an open search's refresh and the scrollbars' marks
/// and end, the visual bell's end, and the step of the sidebar's running dots.
pub(super) fn timers_of(
    window: Option<&AppWindow>,
    pending: &projects::Pending,
    next_blink: Option<Instant>,
) -> impl Iterator<Item = Instant> + use<> {
    let retry = window.and_then(|window| window.retry.deadline());
    // A spare buffer still read after a frame (a bounded tail, never at rest).
    let release = window.and_then(|window| window.release.deadline());
    let timers = [
        next_blink,
        pending.tooltip_at,
        retry,
        pending.animation_at,
        pending.auto_scroll_at,
        pending.search_at,
        pending.marks_at,
        pending.scrollbar_at,
        pending.bell_at,
        pending.spinner_at,
        release,
    ];
    timers.into_iter().flatten()
}

/// Whether `window` is the system's window `id`.
pub(super) fn is_window(window: Option<&AppWindow>, id: WindowId) -> bool {
    window.is_some_and(|window| window.window.id() == id)
}
