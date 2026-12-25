//! The system's window as [`AppWindow`](super::AppWindow) uses it: traits, so that what the app
//! does with several windows is tested without a display (`docs/05` §2).

use winit::dpi::{LogicalSize, PhysicalPosition, PhysicalSize};
use winit::error::{ExternalError, NotSupportedError};
use winit::raw_window_handle::{HasDisplayHandle, HasWindowHandle};
use winit::window::{CursorIcon, Fullscreen, ResizeDirection, UserAttentionType, Window, WindowId};

/// Declares a trait of methods of [`Window`] and has it do each under the same name.
macro_rules! window_trait {
    ($(#[$doc:meta])* $trait:ident {
        $($(#[$on:meta])* fn $name:ident($($arg:ident: $of:ty),*) $(-> $gives:ty)?;)*
    }) => {
        $(#[$doc])*
        pub(crate) trait $trait {
            $($(#[$on])* fn $name(&self $(, $arg: $of)*) $(-> $gives)?;)*
        }

        impl $trait for Window {
            $($(#[$on])* fn $name(&self $(, $arg: $of)*) $(-> $gives)? {
                Self::$name(self $(, $arg)*) // the inherent one: it comes before the trait's
            })*
        }
    };
}

window_trait! {
    /// What the window shows of itself.
    Shown {
        fn id() -> WindowId;
        fn set_title(title: &str);
        fn request_redraw();
        fn set_cursor(cursor: CursorIcon);
        fn set_ime_cursor_area(position: PhysicalPosition<u32>, size: PhysicalSize<u32>);
    }
}

window_trait! {
    /// Its size and place.
    Placed {
        fn scale_factor() -> f64;
        fn inner_size() -> PhysicalSize<u32>;
        fn request_inner_size(size: LogicalSize<f64>) -> Option<PhysicalSize<u32>>;
        fn inner_position() -> Result<PhysicalPosition<i32>, NotSupportedError>;
        fn outer_position() -> Result<PhysicalPosition<i32>, NotSupportedError>;
        fn is_maximized() -> bool;
        fn set_maximized(maximized: bool);
        fn fullscreen() -> Option<Fullscreen>;
        fn set_fullscreen(fullscreen: Option<Fullscreen>);
        fn drag_window() -> Result<(), ExternalError>;
        fn drag_resize_window(direction: ResizeDirection) -> Result<(), ExternalError>;
        fn show_window_menu(position: PhysicalPosition<u32>);
    }
}

window_trait! {
    /// Its place among the other windows of the desktop.
    Raised {
        fn is_minimized() -> Option<bool>;
        fn set_minimized(minimized: bool);
        fn has_focus() -> bool;
        fn focus_window();
        fn request_user_attention(kind: Option<UserAttentionType>);
    }
}

/// How the keys of the window compose.
pub(crate) trait Composing {
    /// `winit`'s `option_as_alt`.
    #[cfg(target_os = "macos")]
    fn option_as_alt(&self) -> winit::platform::macos::OptionAsAlt;
    /// `winit`'s `set_option_as_alt`.
    #[cfg(target_os = "macos")]
    fn set_option_as_alt(&self, option: winit::platform::macos::OptionAsAlt);
}

impl Composing for Window {
    #[cfg(target_os = "macos")]
    fn option_as_alt(&self) -> winit::platform::macos::OptionAsAlt {
        winit::platform::macos::WindowExtMacOS::option_as_alt(self)
    }

    #[cfg(target_os = "macos")]
    fn set_option_as_alt(&self, option: winit::platform::macos::OptionAsAlt) {
        winit::platform::macos::WindowExtMacOS::set_option_as_alt(self, option);
    }
}

/// The display it is on.
pub(crate) trait Displayed {
    /// How often it shows a frame, in thousandths of a hertz; `None` when it is not known.
    fn refresh_millihertz(&self) -> Option<u32>;
}

impl Displayed for Window {
    fn refresh_millihertz(&self) -> Option<u32> {
        self.current_monitor()?.refresh_rate_millihertz()
    }
}

/// The whole window.
pub(crate) trait NativeWindow:
    Shown + Placed + Raised + Composing + Displayed + HasDisplayHandle + HasWindowHandle
{
}

impl NativeWindow for Window {}
