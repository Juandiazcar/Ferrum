//! A window without a display: it notes what the app asks of it, and paints nothing.

use std::cell::{Cell, RefCell};

use ferrum_config::Keybindings;
use ferrum_platform::present::{Canvas, WindowPresenter};
use winit::dpi::LogicalSize;
use winit::error::{ExternalError, NotSupportedError};
use winit::raw_window_handle::{
    DisplayHandle, HandleError, HasDisplayHandle, HasWindowHandle, WindowHandle,
};
use winit::window::{CursorIcon, ResizeDirection, WindowId};

use super::native::{Composing, Displayed, Placed, Raised, Shown};
use super::*;

/// What becomes of a frame.
#[derive(Debug, Clone, Copy, Default)]
pub(crate) enum Presents {
    /// The window has no buffer.
    #[default]
    Nothing,
    Shown,
    /// The compositor reads every buffer.
    Busy,
}

/// What the app asked of a window.
#[derive(Debug, Default)]
pub(crate) struct Asked {
    pub(crate) raised: Cell<usize>,
    pub(crate) minimized: Cell<usize>,
    /// Something else has the keyboard: what the test sets, not what the app asked.
    pub(crate) is_behind: Cell<bool>,
    pub(crate) titles: RefCell<Vec<String>>,
    /// How the system shows it: what the test sets too.
    pub(crate) is_fullscreen: Cell<bool>,
    pub(crate) is_maximized: Cell<bool>,
    pub(crate) is_minimized: Cell<bool>,
    /// How often it was asked whether it is minimized.
    pub(crate) minimized_asks: Cell<u32>,
    /// How often a frame was asked for.
    pub(crate) redraws: Cell<u32>,
    /// The rate of its display: what the test sets.
    pub(crate) millihertz: Cell<Option<u32>>,
    /// What its presenter knows of that.
    pub(crate) interval: Cell<Option<Duration>>,
    /// What becomes of the next frames: what the test sets.
    pub(crate) presents: Cell<Presents>,
    /// How many were shown.
    pub(crate) painted: Cell<u32>,
}

pub(super) struct Fake {
    id: WindowId,
    asked: Rc<Asked>,
}

impl Fake {
    pub(super) fn new(number: u32, asked: &Rc<Asked>) -> Self {
        Self { id: WindowId::from(u64::from(number)), asked: Rc::clone(asked) }
    }
}

impl Shown for Fake {
    fn id(&self) -> WindowId {
        self.id
    }
    fn set_title(&self, title: &str) {
        self.asked.titles.borrow_mut().push(title.to_owned());
    }
    fn request_redraw(&self) {
        self.asked.redraws.set(self.asked.redraws.get() + 1);
    }
    fn set_cursor(&self, _cursor: CursorIcon) {}
    fn set_ime_cursor_area(&self, _position: PhysicalPosition<u32>, _size: PhysicalSize<u32>) {}
}

impl Placed for Fake {
    fn scale_factor(&self) -> f64 {
        1.0
    }
    fn inner_size(&self) -> PhysicalSize<u32> {
        PhysicalSize::new(1_440, 900)
    }
    fn request_inner_size(&self, _size: LogicalSize<f64>) -> Option<PhysicalSize<u32>> {
        None
    }
    fn inner_position(&self) -> Result<PhysicalPosition<i32>, NotSupportedError> {
        Ok(PhysicalPosition::new(0, 0))
    }
    fn outer_position(&self) -> Result<PhysicalPosition<i32>, NotSupportedError> {
        Ok(PhysicalPosition::new(0, 0))
    }
    fn is_maximized(&self) -> bool {
        self.asked.is_maximized.get()
    }
    fn set_maximized(&self, _maximized: bool) {}
    fn fullscreen(&self) -> Option<Fullscreen> {
        self.asked.is_fullscreen.get().then_some(Fullscreen::Borderless(None))
    }
    fn set_fullscreen(&self, _fullscreen: Option<Fullscreen>) {}
    fn drag_window(&self) -> Result<(), ExternalError> {
        Ok(())
    }
    fn drag_resize_window(&self, _direction: ResizeDirection) -> Result<(), ExternalError> {
        Ok(())
    }
    fn show_window_menu(&self, _position: PhysicalPosition<u32>) {}
}

impl Raised for Fake {
    fn is_minimized(&self) -> Option<bool> {
        self.asked.minimized_asks.set(self.asked.minimized_asks.get() + 1);
        Some(self.asked.is_minimized.get())
    }
    fn set_minimized(&self, _minimized: bool) {
        self.asked.minimized.set(self.asked.minimized.get() + 1);
    }
    fn has_focus(&self) -> bool {
        !self.asked.is_behind.get()
    }
    fn focus_window(&self) {
        self.asked.raised.set(self.asked.raised.get() + 1);
    }
    fn request_user_attention(&self, _kind: Option<UserAttentionType>) {}
}

impl Composing for Fake {
    #[cfg(target_os = "macos")]
    fn option_as_alt(&self) -> winit::platform::macos::OptionAsAlt {
        winit::platform::macos::OptionAsAlt::None
    }
    #[cfg(target_os = "macos")]
    fn set_option_as_alt(&self, _option: winit::platform::macos::OptionAsAlt) {}
}

impl HasDisplayHandle for Fake {
    fn display_handle(&self) -> Result<DisplayHandle<'_>, HandleError> {
        Err(HandleError::Unavailable)
    }
}

impl HasWindowHandle for Fake {
    fn window_handle(&self) -> Result<WindowHandle<'_>, HandleError> {
        Err(HandleError::Unavailable)
    }
}

impl Displayed for Fake {
    fn refresh_millihertz(&self) -> Option<u32> {
        self.asked.millihertz.get()
    }
}

impl NativeWindow for Fake {}

struct NoPixels(Rc<Asked>);

impl WindowPresenter for NoPixels {
    fn resize(&mut self, _width: u32, _height: u32) -> Result<(), PresentError> {
        Ok(())
    }
    fn release(&mut self) {}
    fn surface_bytes(&self) -> u64 {
        0
    }
    fn refresh_interval(&self) -> Option<Duration> {
        self.0.interval.get()
    }
    fn present(&mut self, _paint: &mut dyn FnMut(Canvas<'_>) -> bool) -> Presented {
        match self.0.presents.get() {
            Presents::Nothing => Presented::Failed(PresentError::Empty),
            Presents::Busy => Presented::Busy,
            Presents::Shown => {
                self.0.painted.set(self.0.painted.get() + 1);
                Presented::Shown
            }
        }
    }
}

impl AppWindow {
    /// The window `number` that shows `view`, and what the app asks of it.
    pub(crate) fn fake(number: u32, view: WindowView, glyphs: &Glyphs) -> (Self, Rc<Asked>) {
        let asked = Rc::new(Asked::default());
        let window = Rc::new(Fake::new(number, &asked));
        let shortcuts =
            Keymap::new(ferrum_ui::layout::Platform::current(), &Keybindings::default());
        let presenter = Presenter::with(Box::new(NoPixels(Rc::clone(&asked))));
        let (window, option) = ((window as Rc<dyn NativeWindow>, presenter), OptionAsAlt::None);
        (Self::over(window, option, (view, shortcuts), glyphs), asked)
    }
}
