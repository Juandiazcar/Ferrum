//! The titlebar that the windows get, and the question to the window manager of X11 before the
//! first one opens (`docs/11` §4.1).

use std::cell::RefCell;
use std::io;
use std::rc::Rc;

use ferrum_config::Titlebar;
use ferrum_proto::SETTINGS_MINOR;
use winit::raw_window_handle::{DisplayHandle, HandleError, HasDisplayHandle, RawDisplayHandle};

use super::*;
use crate::app::desktop::{Answer, Frames, WindowManager};

/// `docs/11` §4.1: the platform's titlebar where the user or the window manager calls for it.
#[test]
fn windows_have_the_native_titlebar_when_the_window_manager_needs_it() {
    let mut h = harness(SETTINGS_MINOR);
    let pairs = [
        (Frames::Unasked, TitlebarStyle::Custom),
        (Frames::Any, TitlebarStyle::Custom),
        (Frames::Native, TitlebarStyle::Native),
        (Frames::Asked, TitlebarStyle::Native),
    ];
    for (frames, expected) in pairs {
        h.app.desktop.frames = frames;
        assert_eq!(h.app.style().titlebar, expected, "{frames:?}");
    }
    h.app.desktop.frames = Frames::Any;
    h.app.settings.window.titlebar = Titlebar::Native;
    assert_eq!(h.app.style().titlebar, TitlebarStyle::Native, "the user's choice");
}

/// A window manager that is asked and answers when the test does.
#[derive(Clone, Default)]
struct Asked(Rc<RefCell<Vec<Answer>>>);

impl WindowManager for Asked {
    fn can_ask(&self, _display: RawDisplayHandle) -> bool {
        true
    }

    fn ask(&self, answer: Answer) -> io::Result<()> {
        self.0.borrow_mut().push(answer);
        Ok(())
    }
}

/// A display; any will do.
struct Display;

impl HasDisplayHandle for Display {
    fn display_handle(&self) -> Result<DisplayHandle<'_>, HandleError> {
        Ok(DisplayHandle::appkit())
    }
}

/// `docs/11` §4.1: the window manager of X11 is asked once, when Ferrum's titlebar is wanted, and
/// what it answers comes as an event.
#[test]
fn the_window_manager_is_asked_before_the_first_window() {
    for (is_native, expected) in [(true, Frames::Native), (false, Frames::Any)] {
        let mut h = harness(SETTINGS_MINOR);
        let asked = Asked::default();
        h.app.desktop.manager = Box::new(asked.clone());
        let (sender, events) = channel();
        h.app.desktop.events = Some(Arc::new(Channel(Mutex::new(sender))));
        h.app.settings.window.titlebar = Titlebar::Native;
        assert!(!h.app.waits_for_frames(&Display), "the user's choice needs no answer");
        assert_eq!(asked.0.borrow().len(), 0);
        h.app.settings.window.titlebar = Titlebar::Custom;
        assert!(h.app.waits_for_frames(&Display) && h.app.waits_for_frames(&Display));
        let answer = asked.0.borrow_mut().pop().unwrap();
        assert_eq!(asked.0.borrow().len(), 0, "once");
        answer(is_native);
        let event = events.recv_timeout(DEADLINE).unwrap();
        assert!(matches!(event, UserEvent::Frames(frames) if frames == expected), "{event:?}");
    }
}
