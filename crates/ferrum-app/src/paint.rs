//! Presenting a frame (`docs/02` §6): the window's buffer is painted in place (no intermediate
//! pixmap, `docs/03` §5) and presented with the damage rectangles the UI returns, through the
//! platform's [`WindowPresenter`] (`ferrum-platform`: `softbuffer` on Linux and Windows, the
//! `IOSurface` presenter on macOS, `docs/11` §3). It is released while the window is minimized
//! or fully covered and created again when it shows (`docs/03` §5 mitigation 4).

use std::rc::Rc;
use std::time::Instant;

use ferrum_platform::present::{Canvas, Presented, Region, WindowPresenter, window_presenter};
use ferrum_render::{Glyphs, Rect, Target};
use ferrum_ui::WindowView;
use winit::window::Window;

#[path = "paint/retry.rs"]
mod retry;
pub(crate) use retry::{FrameRetry, ReleaseCheck};

/// Most damage rectangles passed to the compositor; past it the frame presents their union
/// (one rectangle per region and per changed terminal row is the usual count).
const MAX_DAMAGE_RECTS: usize = 64;

/// A window's pixel buffer.
pub(crate) struct Presenter {
    buffer: Box<dyn WindowPresenter>,
    size: (u32, u32),
    /// A copy of the next presented frame was asked for (the test script's `snapshot`).
    capture: Option<Vec<u32>>,
    /// When the last [`present`](Self::present) painted its frame into the buffer, ready to
    /// present (`docs/03` §4: keystroke to frame-ready, without the compositor's part); `None`
    /// when it painted nothing (no buffer, or the buffer was still in use).
    pub(crate) painted_at: Option<Instant>,
}

impl Presenter {
    /// The buffer of `window`.
    ///
    /// # Errors
    /// The platform's error of creating the presenter.
    pub(crate) fn new(window: &Rc<Window>) -> anyhow::Result<Self> {
        Ok(Self::with(window_presenter(Rc::clone(window))?))
    }

    pub(crate) fn with(buffer: Box<dyn WindowPresenter>) -> Self {
        Self { buffer, size: (0, 0), capture: None, painted_at: None }
    }

    /// Sizes the buffers to the window, creating them when released; a zero-sized (minimized)
    /// window releases them.
    pub(crate) fn resize(&mut self, size: (u32, u32)) {
        if size.0 == 0 || size.1 == 0 {
            return self.release();
        }
        match self.buffer.resize(size.0, size.1) {
            Ok(()) => self.size = size,
            Err(error) => tracing::warn!(%error, "the window buffer could not be sized"),
        }
    }

    /// Frees the window's buffers (minimized or covered); the next [`resize`](Self::resize)
    /// creates them again.
    pub(crate) fn release(&mut self) {
        self.buffer.release();
        self.size = (0, 0);
    }

    /// Copies the next frame's pixels; [`take_capture`](Self::take_capture) returns them.
    pub(crate) fn capture_next(&mut self) {
        self.capture = Some(Vec::new());
    }

    /// The captured frame (`width`, `height`, pixels as `0RGB`), once painted.
    pub(crate) fn take_capture(&mut self) -> Option<(u32, u32, Vec<u32>)> {
        if self.capture.as_ref().is_none_or(Vec::is_empty) {
            return None;
        }
        let pixels = self.capture.take()?;
        Some((self.size.0, self.size.1, pixels))
    }

    /// Bytes of the buffers as the process's memory counts them (`docs/03` §1 reports the
    /// window surface on its own line).
    pub(crate) fn surface_bytes(&self) -> u64 {
        self.buffer.surface_bytes()
    }

    /// The display interval a waiting frame is asked again after (`None`: not told).
    pub(crate) fn refresh_interval(&self) -> Option<std::time::Duration> {
        self.buffer.refresh_interval()
    }

    /// Lets the system discard the spare buffers the compositor let go; `true` while one is
    /// still read (checked again one display interval later).
    pub(crate) fn release_spares(&mut self) -> bool {
        self.buffer.release_spares()
    }

    /// Paints `view` into the next buffer and presents the damage; nothing changed, nothing is
    /// presented. [`Presented::Busy`]: nothing was painted, and `view` keeps its changes for
    /// the next frame.
    pub(crate) fn present(&mut self, view: &mut WindowView, glyphs: &mut Glyphs) -> Presented {
        self.painted_at = None;
        let size = self.size;
        let (capture, painted_at) = (&mut self.capture, &mut self.painted_at);
        let mut paint = |canvas: Canvas<'_>| {
            let painted = paint_frame((view, glyphs), canvas, size, capture);
            if painted {
                *painted_at = Some(Instant::now());
            }
            painted
        };
        self.buffer.present(&mut paint)
    }
}

/// Paints `view` into `canvas` (a frame of `width` × `height`) and fills its damage; `false`
/// when the canvas is not such a frame.
fn paint_frame(
    (view, glyphs): (&mut WindowView, &mut Glyphs),
    canvas: Canvas<'_>,
    (width, height): (u32, u32),
    capture: &mut Option<Vec<u32>>,
) -> bool {
    let Canvas { pixels, age, damage } = canvas;
    let Ok(mut target) = Target::new(&mut *pixels, width, height) else { return false };
    let painted = view.paint(glyphs, &mut target, age);
    if painted.len() > MAX_DAMAGE_RECTS {
        let union = painted.iter().fold(Rect::default(), |all, rect| {
            if all.is_empty() { *rect } else { all.union(rect) }
        });
        damage.push(region(union));
    } else {
        damage.extend(painted.iter().filter(|rect| !rect.is_empty()).map(|rect| region(*rect)));
    }
    if let Some(copy) = capture
        && copy.is_empty()
    {
        copy.extend_from_slice(pixels);
    }
    true
}

fn region(rect: Rect) -> Region {
    Region { x: rect.x, y: rect.y, width: rect.width, height: rect.height }
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;
    use std::rc::Rc;
    use std::time::Duration;

    use ferrum_config::{Keybindings, Settings};
    use ferrum_platform::present::PresentError;
    use ferrum_render::font::{Family, Fonts};
    use ferrum_ui::layout::{Platform, TitlebarStyle};
    use ferrum_ui::model::Model;
    use ferrum_ui::{Keymap, Theme, UiEvent, WindowStyle};

    use super::*;

    /// A small window.
    const SIZE: (u32, u32) = (320, 200);
    /// A 60 Hz display.
    const INTERVAL: Duration = Duration::from_micros(16_667);
    /// The glyph cache of the test.
    const CACHE_BYTES: usize = 1 << 20;

    /// What the fake buffer shares with the test: frames it refuses, and the damage it was
    /// last given.
    #[derive(Default)]
    struct Shared {
        busy: u32,
        presented: Vec<Region>,
    }

    /// One buffer that the compositor reads for the next `busy` frames.
    struct Fake {
        pixels: Vec<u32>,
        age: u8,
        shared: Rc<RefCell<Shared>>,
    }

    impl WindowPresenter for Fake {
        fn resize(&mut self, _width: u32, _height: u32) -> Result<(), PresentError> {
            Ok(())
        }

        fn release(&mut self) {}

        fn surface_bytes(&self) -> u64 {
            0
        }

        fn present(&mut self, paint: &mut dyn FnMut(Canvas<'_>) -> bool) -> Presented {
            let mut shared = self.shared.borrow_mut();
            if shared.busy > 0 {
                shared.busy -= 1;
                return Presented::Busy; // the painter is not called
            }
            let mut damage = Vec::new();
            assert!(paint(Canvas { pixels: &mut self.pixels, age: self.age, damage: &mut damage }));
            self.age = 1; // the buffer holds the frame just painted
            shared.presented = damage;
            Presented::Shown
        }
    }

    fn view(glyphs: &Glyphs) -> WindowView {
        let platform = Platform::current();
        let keymap = Keymap::new(platform, &Keybindings::default());
        let style = WindowStyle { platform, titlebar: TitlebarStyle::Custom };
        let mut view =
            WindowView::new(style, &Settings::default(), Theme::ferrum_dark().unwrap(), keymap);
        let mut out = Vec::new();
        view.handle(&UiEvent::Resized { size: SIZE, scale_factor: 1.0 }, &mut out);
        view.prepare(glyphs, &mut out).unwrap();
        view
    }

    #[test]
    fn a_frame_whose_retries_ran_out_keeps_its_damage_for_the_next_event() {
        let mut glyphs = Glyphs::new(Fonts::new(Family::Embedded, None).unwrap(), CACHE_BYTES);
        let mut view = view(&glyphs);
        let shared = Rc::new(RefCell::new(Shared::default()));
        let pixels = vec![0; usize::try_from(SIZE.0 * SIZE.1).unwrap()];
        let fake = Fake { pixels, age: 0, shared: Rc::clone(&shared) };
        let mut presenter = Presenter::with(Box::new(fake));
        presenter.resize(SIZE);
        assert_eq!(presenter.present(&mut view, &mut glyphs), Presented::Shown, "first frame");
        let model = Model { is_connected: true, ..Model::default() };
        assert!(view.set_model(model), "the status bar changes: a frame to paint");
        shared.borrow_mut().busy = retry::MAX_RETRIES + 1;
        let (mut retry, mut now) = (FrameRetry::default(), Instant::now());
        while presenter.present(&mut view, &mut glyphs) == Presented::Busy {
            retry.busy(now, Some(INTERVAL));
            let Some(deadline) = retry.deadline() else { break };
            now = deadline; // the loop's deadline, on a clock advanced by hand
        }
        assert_eq!(retry.deadline(), None, "the retries ran out: no wakeup left");
        assert!(retry.woken(), "an event (focus, the window shown again) paints the frame");
        assert_eq!(presenter.present(&mut view, &mut glyphs), Presented::Shown);
        let damage = shared.borrow().presented.clone();
        assert!(!damage.is_empty(), "the change was kept, not dropped");
        assert!(damage.iter().all(|region| region.height < SIZE.1), "only what changed");
    }
}
