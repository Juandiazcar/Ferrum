//! The least a window like Ferrum's costs on macOS (`AC-MEM-02`): `winit`'s event loop and window
//! with the attributes of `window/convert.rs`, and with `menu` a menu bar of the same frameworks;
//! `inactive` opens it behind the app in use, whose window is cheaper.
//! Nothing of Ferrum runs, nothing is painted, and the allocator is the system's. It prints its
//! process number and stays until its window is closed: read it with `footprint -v -p <pid>`.
//! For scale 1 run it from an app bundle with `NSHighResolutionCapable` false (`xtask memcheck`).

#![allow(clippy::print_stdout, reason = "a measuring tool: its number is its output")]

#[cfg(target_os = "macos")]
mod mac {
    use muda::{AboutMetadata, Menu, MenuItem, PredefinedMenuItem, Submenu};
    use winit::application::ApplicationHandler;
    use winit::dpi::LogicalSize;
    use winit::event::WindowEvent;
    use winit::event_loop::{ActiveEventLoop, EventLoop};
    use winit::platform::macos::{EventLoopBuilderExtMacOS as _, WindowAttributesExtMacOS as _};
    use winit::window::{Window, WindowId};

    /// The reference window (`docs/03` §1).
    const SIZE: LogicalSize<f64> = LogicalSize::new(1_440.0, 900.0);

    fn has(option: &str) -> bool {
        std::env::args().any(|argument| argument == option)
    }

    #[derive(Default)]
    struct Floor {
        window: Option<Window>,
        menu: Option<Menu>,
    }

    fn menu() -> muda::Result<Menu> {
        let item = |title: &str| MenuItem::with_id(title, title, true, None);
        let line = PredefinedMenuItem::separator;
        let about = PredefinedMenuItem::about(None, Some(AboutMetadata::default()));
        let app = Submenu::with_items(
            "Floor",
            true,
            &[
                &about,
                &line(),
                &item("Settings"),
                &item("Secure"),
                &line(),
                &item("Hide"),
                &item("Hide others"),
                &PredefinedMenuItem::show_all(None),
                &line(),
                &item("Quit"),
            ],
        )?;
        let edit = [&item("Copy"), &item("Paste"), &item("Select all")];
        let edit = Submenu::with_items("Edit", true, &edit.map(|item| item as _))?;
        let window = Submenu::with_items("Window", true, &[&item("Minimize")])?;
        let menu = Menu::with_items(&[&app, &edit, &window])?;
        menu.init_for_nsapp();
        Ok(menu)
    }

    impl ApplicationHandler for Floor {
        fn resumed(&mut self, event_loop: &ActiveEventLoop) {
            if has("menu") {
                self.menu = menu().inspect_err(|error| println!("no menu: {error}")).ok();
            }
            let attributes = Window::default_attributes()
                .with_title("Floor")
                .with_inner_size(SIZE)
                .with_titlebar_transparent(true)
                .with_fullsize_content_view(true)
                .with_title_hidden(true)
                .with_active(!has("inactive"));
            match event_loop.create_window(attributes) {
                Ok(window) => {
                    println!("pid {} scale {}", std::process::id(), window.scale_factor());
                    self.window = Some(window);
                }
                Err(error) => {
                    println!("no window: {error}");
                    event_loop.exit();
                }
            }
        }

        fn window_event(&mut self, event_loop: &ActiveEventLoop, _: WindowId, event: WindowEvent) {
            if let WindowEvent::Focused(is_focused) = event {
                println!("focused {is_focused}");
            }
            if event == WindowEvent::CloseRequested {
                event_loop.exit();
            }
        }
    }

    pub(super) fn run() -> Result<(), winit::error::EventLoopError> {
        let is_active = !has("inactive");
        let mut event_loop = EventLoop::builder();
        event_loop
            .with_activate_ignoring_other_apps(is_active)
            .build()?
            .run_app(&mut Floor::default())
    }
}

#[cfg(target_os = "macos")]
fn main() -> Result<(), winit::error::EventLoopError> {
    mac::run()
}

#[cfg(not(target_os = "macos"))]
fn main() {
    println!("only macOS has this floor to measure");
}
