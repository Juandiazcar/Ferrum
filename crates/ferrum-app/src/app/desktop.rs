//! What the app has from the desktop it runs on. On X11 the window manager is asked whether
//! windows need the platform's frame (`ferrum_platform::window_manager`): the answer comes as an
//! event, for the server may be slow, and the first window opens once it is there.

use ferrum_config::Titlebar;
use ferrum_platform::window_manager;
use ferrum_ui::WindowStyle;
use ferrum_ui::layout::{Platform, TitlebarStyle};
use winit::event_loop::{ActiveEventLoop, EventLoopProxy};
use winit::raw_window_handle::HasDisplayHandle as _;

use super::{App, UserEvent};
use crate::script::Stage;

/// Whether the window manager calls for the platform's frames.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) enum Frames {
    /// Nobody needed to know yet.
    #[default]
    Unasked,
    /// The answer is on its way ([`UserEvent::Frames`]).
    Asked,
    /// It does.
    Native,
    /// It does not.
    Any,
}

/// See the module.
#[derive(Default)]
pub(super) struct Desktop {
    pub(super) frames: Frames,
    /// Where answers go; `None` in tests.
    pub(super) events: Option<EventLoopProxy<UserEvent>>,
    /// The menu bar and what it switches (`menus.rs`).
    #[cfg(target_os = "macos")]
    pub(super) menu: crate::menu::MenuBar,
    #[cfg(target_os = "macos")]
    pub(super) secure: super::menus::SecureEntry,
}

impl App {
    pub(super) fn style(&self) -> WindowStyle {
        // Without an answer it is the frame that any window manager can move.
        let is_needed = matches!(self.desktop.frames, Frames::Native | Frames::Asked);
        let is_native = self.has_chosen_native() || is_needed;
        let titlebar = if is_native { TitlebarStyle::Native } else { TitlebarStyle::Custom };
        WindowStyle { platform: Platform::current(), titlebar }
    }

    fn has_chosen_native(&self) -> bool {
        self.options.native_titlebar || self.settings.window.titlebar == Titlebar::Native
    }

    /// Whether the windows have to wait for the window manager's answer; it is asked the first
    /// time Ferrum's own titlebar is wanted.
    pub(super) fn waits_for_frames(&mut self, event_loop: &ActiveEventLoop) -> bool {
        if self.desktop.frames == Frames::Unasked && !self.has_chosen_native() {
            let display = event_loop.display_handle().ok();
            let can_ask = display.is_some_and(|it| window_manager::can_ask(it.as_raw()));
            self.desktop.frames = if can_ask { self.ask_frames() } else { Frames::Any };
        }
        self.desktop.frames == Frames::Asked && !self.has_chosen_native()
    }

    fn ask_frames(&self) -> Frames {
        let Some(events) = self.desktop.events.clone() else { return Frames::Native };
        let asked = window_manager::ask(move |is_native| {
            let frames = if is_native { Frames::Native } else { Frames::Any };
            let _exiting = events.send_event(UserEvent::Frames(frames)); // no loop: no app
        });
        match asked {
            Ok(()) => Frames::Asked,
            Err(error) => {
                tracing::warn!(kind = ?error.kind(), "the window manager could not be asked");
                Frames::Native
            }
        }
    }

    /// The window manager answered: the windows that waited open, or are made again
    /// (`settle_windows`).
    pub(super) fn frames_told(&mut self, frames: Frames, event_loop: &ActiveEventLoop) {
        self.desktop.frames = frames;
        if self.window.is_none() {
            self.open_first_window(event_loop);
        }
    }

    pub(super) fn open_first_window(&mut self, event_loop: &ActiveEventLoop) {
        self.script_stage(Stage::BeforeWindow);
        if !self.sampling() {
            self.open_window(event_loop);
        }
    }
}
