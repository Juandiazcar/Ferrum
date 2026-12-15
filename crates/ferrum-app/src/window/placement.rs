//! Where the window opens: the saved size and place (`window.toml`), fitted inside the display
//! that holds the saved place, else the primary display, so it never opens partly off-screen.

use ferrum_config::WindowState as SavedWindow;
use winit::dpi::{LogicalSize, PhysicalPosition, PhysicalSize};
use winit::event_loop::ActiveEventLoop;
use winit::window::WindowAttributes;

/// The saved size (first run: the reference window of `docs/03` §1, the `window.toml` default)
/// and place, fitted inside the display that holds the saved place, else the primary display.
pub(super) fn placed(
    event_loop: &ActiveEventLoop,
    attributes: WindowAttributes,
    state: &SavedWindow,
) -> WindowAttributes {
    let size = LogicalSize::new(f64::from(state.width.get()), f64::from(state.height.get()));
    let saved = state.position;
    let display = saved
        .and_then(|at| event_loop.available_monitors().find(|m| area_of(m).contains(at)))
        .or_else(|| event_loop.primary_monitor());
    let Some(display) = display else { return attributes.with_inner_size(size) };
    let wanted = size.to_physical::<u32>(display.scale_factor());
    let (size, at) = area_of(&display).fit((wanted.width, wanted.height), saved);
    let attributes = attributes.with_inner_size(PhysicalSize::new(size.0, size.1));
    match at {
        Some((x, y)) => attributes.with_position(PhysicalPosition::new(x, y)),
        None => attributes,
    }
}

fn area_of(monitor: &winit::monitor::MonitorHandle) -> Area {
    let (at, size) = (monitor.position(), monitor.size());
    Area { x: at.x, y: at.y, width: size.width, height: size.height }
}

/// A window's size and its place, if any, in physical pixels.
type Placement = ((u32, u32), Option<(i32, i32)>);

/// A display's rectangle in physical desktop pixels.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Area {
    x: i32,
    y: i32,
    width: u32,
    height: u32,
}

impl Area {
    fn contains(self, (x, y): (i32, i32)) -> bool {
        let (right, bottom) = (
            self.x.saturating_add_unsigned(self.width),
            self.y.saturating_add_unsigned(self.height),
        );
        (self.x..right).contains(&x) && (self.y..bottom).contains(&y)
    }

    /// `size` at most the area's, and the place `at` moved so the whole window is inside.
    fn fit(self, size: (u32, u32), at: Option<(i32, i32)>) -> Placement {
        let size = (size.0.min(self.width), size.1.min(self.height));
        let clamp = |start: i32, extent: u32, place: i32, length: u32| {
            let last = start.saturating_add_unsigned(extent.saturating_sub(length));
            place.clamp(start, last)
        };
        let at = at.map(|(x, y)| {
            (clamp(self.x, self.width, x, size.0), clamp(self.y, self.height, y, size.1))
        });
        (size, at)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SECOND: Area = Area { x: 1_920, y: 0, width: 1_280, height: 800 };

    #[test]
    fn a_saved_window_is_fitted_inside_its_display() {
        assert!(SECOND.contains((2_000, 10)) && !SECOND.contains((100, 10)));
        let inside = SECOND.fit((800, 600), Some((2_000, 100)));
        assert_eq!(inside, ((800, 600), Some((2_000, 100))), "already inside: unchanged");
        let overhanging = SECOND.fit((800, 600), Some((3_000, 500)));
        assert_eq!(overhanging, ((800, 600), Some((2_400, 200))), "pulled back inside");
        let too_big = SECOND.fit((2_000, 1_000), Some((1_950, 50)));
        assert_eq!(too_big, ((1_280, 800), Some((1_920, 0))), "shrunk to the display");
        assert_eq!(SECOND.fit((900, 700), None), ((900, 700), None), "no saved place");
    }
}
