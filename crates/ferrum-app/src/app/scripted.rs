//! Running the test script (`crate::script`) as the app's events arrive.

use std::fmt::Write as _;
use std::time::{Instant, SystemTime};

use ferrum_config::Chord;
use ferrum_ui::input::{KeyEvent, Modifiers};
use ferrum_ui::{Action, Point, UiEvent, WheelDelta, press_of};
use winit::dpi::{LogicalSize, PhysicalSize};
use winit::event_loop::ActiveEventLoop;

use super::App;
use crate::ipc::Visibility;
use crate::script::{self, Chore, Stage, Step};
use crate::window::AppWindow;

/// The middle of a window of `size`, which is in the pane.
fn middle_of(size: PhysicalSize<u32>) -> Point {
    Point::new(size.width / 2, size.height / 2)
}

impl App {
    /// Runs script steps until one has to wait.
    pub(super) fn run_script(&mut self, event_loop: &ActiveEventLoop) {
        while let Some(step) = self.script.as_ref().and_then(|s| s.current()).cloned() {
            let wanted = self.script.as_ref().and_then(|script| script.window);
            let parked = |number| self.others.iter().position(|other| other.number == number);
            let done = match wanted.and_then(parked) {
                Some(index) => self.with_parked(index, |app| app.script_step(&step, event_loop)),
                None => self.script_step(&step, event_loop),
            };
            self.run_actions(event_loop);
            if !done {
                return;
            }
            if let Some(script) = &mut self.script {
                script.advance();
            }
        }
    }

    /// Runs `step`; `false` while it waits.
    fn script_step(&mut self, step: &Step, event_loop: &ActiveEventLoop) -> bool {
        let Some(window) = &mut self.window else { return false };
        let input = matches!(
            step,
            Step::Type(_) | Step::Key(_) | Step::Latency { .. } | Step::Scroll { .. }
        );
        if input
            && window.view.terminal().and_then(ferrum_ui::terminal::TerminalView::session).is_none()
        {
            return false; // keys wait for a session to type into
        }
        match step {
            Step::WaitText(text) => return shows(window, text),
            Step::WaitTitle(title) => return window.title() == *title,
            Step::Type(text) => {
                for ch in text.chars() {
                    let typed = ch.to_string();
                    let event = KeyEvent::typed(&typed, Modifiers::NONE);
                    window.view.handle(&UiEvent::Key(event), &mut self.actions);
                }
            }
            Step::Key(name) | Step::Chord(name) => {
                if let Some(event) = Chord::parse(name).as_ref().and_then(press_of) {
                    window.view.handle(&UiEvent::Key(event), &mut self.actions);
                } else {
                    tracing::error!("a test script key is unknown");
                }
            }
            Step::Snapshot(path) => return self.snapshot(path),
            Step::Latency { .. }
            | Step::Scroll { .. }
            | Step::Frames { .. }
            | Step::Shown { .. } => return self.timed_step(step),
            Step::Ready(path) => self.ipc.script(Chore::Write(path.clone(), Vec::new())),
            Step::Report(path) => self.report(path),
            Step::Desktop(path) => return self.describe_desktop(path),
            Step::QuickTerminal => {
                if !self.state.is_synced {
                    return false;
                }
                self.quick_terminal();
            }
            Step::Resize(width, height) => {
                let size = LogicalSize::new(f64::from(*width), f64::from(*height));
                let _pending = window.window.request_inner_size(size);
            }
            Step::Minimize => return self.minimize(),
            Step::Restore => return self.restore(),
            Step::WaitFonts => {
                // Done once no character waits for the system fonts; the next frame shows them.
                if self.glyphs.wants_system_fonts() {
                    return false;
                }
                window.window.request_redraw();
            }
            Step::Window(number) => return self.choose_window(*number),
            Step::Windows(count) => return self.window_numbers().count() == *count,
            Step::CloseWindow => self.actions.push(Action::CloseWindow),
            Step::Quit => event_loop.exit(),
        }
        true
    }

    /// A step that times something, void while the window cannot be seen; whether it is done.
    pub(super) fn timed_step(&mut self, step: &Step) -> bool {
        self.note_covered();
        match step {
            Step::Frames { path, .. } | Step::Shown { path, .. } => self.write_times(path, step),
            _ => self.latency(step),
        }
    }

    /// Tells the script when the window cannot be seen.
    fn note_covered(&mut self) {
        if self.window.as_ref().is_some_and(|window| window.visibility == Visibility::Hidden)
            && let Some(script) = &mut self.script
        {
            script.covered();
        }
    }

    /// Writes the times that `step` asks for, once there are; whether it is done.
    fn write_times(&mut self, path: &std::path::Path, step: &Step) -> bool {
        let times = self.script.as_mut().and_then(|script| match step {
            Step::Frames { count, .. } => script.frames(*count),
            _ => script.shown(),
        });
        let is_done = times.is_some();
        if let Some(times) = times {
            self.ipc.script(Chore::Write(path.to_owned(), times.into_bytes()));
        }
        is_done
    }

    /// The next steps are for window `number`, once it is open.
    fn choose_window(&mut self, number: u32) -> bool {
        let is_open = self.window_numbers().any(|open| open == number);
        if let Some(script) = self.script.as_mut().filter(|_| is_open) {
            script.window = Some(number);
        }
        is_open
    }

    /// The numbers of the windows that are open.
    fn window_numbers(&self) -> impl Iterator<Item = u32> {
        let own = self.window.is_some().then_some(self.number);
        let parked = self.others.iter().filter(|other| other.window.is_some());
        own.into_iter().chain(parked.map(|other| other.number))
    }

    fn snapshot(&mut self, path: &std::path::Path) -> bool {
        let Some(window) = &mut self.window else { return false };
        if let Some((width, height, pixels)) = window.presenter.take_capture() {
            self.ipc.script(Chore::Write(path.to_owned(), script::bmp(width, height, &pixels)));
            return true;
        }
        window.presenter.capture_next();
        window.window.request_redraw();
        false
    }

    /// Types one key, or turns the wheel by one notch, at a time; each is timed until the frame
    /// that shows its echo, or the rows it brought, is presented.
    fn latency(&mut self, step: &Step) -> bool {
        let (Step::Latency { count, path } | Step::Scroll { count, path }) = step else {
            return true;
        };
        let Some(script) = &mut self.script else { return false };
        if let Some(out) = script.take_latencies(*count) {
            self.ipc.script(Chore::Write(path.to_owned(), out.into_bytes()));
            return true;
        }
        if script.keystroke.is_some() || script.resume_at.is_some_and(|at| at > Instant::now()) {
            return false;
        }
        let scrolls = matches!(step, Step::Scroll { .. });
        if scrolls && script.latencies.is_empty() && script.resume_at.is_none() {
            script.resume_at = Some(Instant::now() + script::SCROLL_START);
            // The pointer rests in the pane before the first notch: coming in shows its `…`, a
            // frame of its own.
            if let Some(window) = &mut self.window {
                let middle = middle_of(window.window.inner_size());
                window.view.handle(&UiEvent::PointerMoved(middle), &mut self.actions);
            }
            return false;
        }
        let now = Instant::now();
        // A time that has passed: the loop turns without a sleep until the echo is there, as in
        // every version this one is compared with (`script.rs`). A notch finds the app asleep.
        script.resume_at = (!scrolls).then_some(now);
        script.keystroke = Some((now, false));
        let Some(window) = &mut self.window else { return false };
        let event = if scrolls {
            let middle = middle_of(window.window.inner_size());
            window.view.handle(&UiEvent::PointerMoved(middle), &mut self.actions);
            UiEvent::Wheel(WheelDelta::Lines(1.0))
        } else {
            UiEvent::Key(KeyEvent::typed("x", Modifiers::NONE))
        };
        window.view.handle(&event, &mut self.actions);
        false
    }

    /// A daemon frame changed the pane: the echo of a timed keystroke arrived.
    pub(super) fn script_echo(&mut self) {
        if let Some((_, echoed)) = self.script.as_mut().and_then(|s| s.keystroke.as_mut()) {
            *echoed = true;
        }
    }

    /// A frame was presented: the first one, and the end of a timed keystroke, which is timed
    /// to the moment the frame was painted (`docs/03` §4: frame-ready, without scan-out). A
    /// present that painted nothing (no surface) ends nothing: the key stays pending.
    pub(super) fn frame_presented(&mut self) {
        let Some(painted) = self.window.as_ref().and_then(|w| w.presenter.painted_at) else {
            return;
        };
        self.script_stage(Stage::FirstFrame);
        let Some(script) = &mut self.script else { return };
        let now = SystemTime::now();
        script.frame_shown(now);
        if script.times_frames()
            && let Some(window) = &self.window
        {
            script.pane_shown(now, panes_text(window));
        }
        if let Some(Step::Shown { text, .. }) = script.current()
            && script.text_frame.is_none()
            && self.window.as_ref().is_some_and(|window| shows(window, text))
        {
            script.text_frame = Some(now);
        }
        if let Some((typed, true)) = script.keystroke {
            let elapsed = painted.saturating_duration_since(typed);
            let micros = u64::try_from(elapsed.as_micros()).unwrap_or(u64::MAX);
            script.latencies.push(micros);
            script.keystroke = None;
            let scrolls = matches!(script.current(), Some(Step::Scroll { .. }));
            let pause = if scrolls { script::SCROLL_INTERVAL } else { script::TYPING_INTERVAL };
            script.resume_at = Some(Instant::now() + pause);
        }
    }

    /// Samples the memory at `stage`, the first time it is reached, for a script that reports it;
    /// the app waits for it ([`sampling`](Self::sampling)).
    pub(super) fn script_stage(&mut self, stage: Stage) {
        let Some(script) = &mut self.script else { return };
        if !script.first_reach(stage) {
            return;
        }
        // The app waits for a sample before it opens the window or paints again, so the sample
        // sees it as it was at its stage, except after creating the window: an app without a
        // script paints its first frame at once, and on macOS a first present that waits makes
        // the compositor charge its own backing store of the window (12.4 MB more at the first
        // frame on an Apple M2), which no real run pays.
        if stage != Stage::WindowCreated {
            script.awaiting = Some(stage);
        }
        self.ipc.script(Chore::Sample(stage));
    }

    /// Whether a script's memory sample is being taken (nothing is opened or painted then).
    pub(super) fn sampling(&self) -> bool {
        self.script.as_ref().is_some_and(|script| script.awaiting.is_some())
    }

    /// The IPC thread took the sample of `stage`: the window opens after the first one, and
    /// the frames held back are painted.
    pub(super) fn sampled(&mut self, stage: Stage, event_loop: &ActiveEventLoop) {
        if let Some(script) = &mut self.script {
            script.awaiting = None;
        }
        match &self.window {
            None if stage == Stage::BeforeWindow => self.open_window(event_loop),
            Some(window) => window.window.request_redraw(),
            None => {}
        }
        while !self.sampling() && !self.held.is_empty() {
            let message = self.held.remove(0);
            self.daemon_message(&message);
        }
    }

    /// Minimizes the window; done once it is hidden (its surface released, sampled), or after
    /// [`script::WINDOW_WAIT`] when the window manager does not minimize it.
    fn minimize(&mut self) -> bool {
        let (Some(window), Some(script)) = (&self.window, &mut self.script) else { return false };
        let now = Instant::now();
        let Some(give_up) = script.resume_at else {
            window.window.set_minimized(true);
            script.resume_at = Some(now + script::WINDOW_WAIT);
            return false;
        };
        // Hidden by the minimize, not only covered (where the platform tells them apart).
        let hidden =
            window.visibility == Visibility::Hidden && window.window.is_minimized() != Some(false);
        if !hidden && give_up > now {
            return false;
        }
        script.resume_at = None;
        if hidden {
            self.script_stage(Stage::Minimized);
        } else {
            tracing::warn!("the window was not minimized; no hidden-state sample");
        }
        true
    }

    /// Restores the window; done once a frame is presented after it (sampled), or after
    /// [`script::WINDOW_WAIT`].
    fn restore(&mut self) -> bool {
        let (Some(window), Some(script)) = (&self.window, &mut self.script) else { return false };
        let now = Instant::now();
        let Some(give_up) = script.resume_at else {
            window.window.set_minimized(false);
            window.window.request_redraw();
            script.resume_at = Some(now + script::WINDOW_WAIT);
            return false;
        };
        let asked = give_up.checked_sub(script::WINDOW_WAIT).unwrap_or(give_up);
        let painted = window.presenter.painted_at.is_some_and(|at| at > asked);
        let shown = painted && window.visibility == Visibility::Visible;
        if !shown && give_up > now {
            return false;
        }
        script.resume_at = None;
        if shown {
            self.script_stage(Stage::Restored);
        } else {
            tracing::warn!("the window was not restored in time; no restored sample");
        }
        true
    }

    /// What the system has of the window and of the menu bar (`tests/real_window.rs`), once it has
    /// both.
    fn describe_desktop(&self, path: &std::path::Path) -> bool {
        let mut out = format!("Frames {:?}\n", self.desktop.frames);
        if let Some(window) = &self.window {
            let _ = writeln!(out, "Focused {}", window.window.has_focus());
            #[cfg(target_os = "macos")]
            let _ = writeln!(out, "OptionAsAlt {:?}", window.window.option_as_alt());
        }
        #[cfg(target_os = "macos")]
        {
            let _ = writeln!(out, "SavesWindows {:?}", ferrum_platform::restoration::is_on());
            let Some(look) = self.desktop.menu.look() else { return false };
            let _ = write!(out, "{look}");
        }
        self.ipc.script(Chore::Write(path.to_owned(), out.into_bytes()));
        true
    }

    /// The memory report (`docs/03` §1): the process at each stage, the window's scale, and the
    /// surface and the glyph cache, which the budget counts on their own lines.
    fn report(&mut self, path: &std::path::Path) {
        let mut out = String::new();
        let surface = self.window.as_ref().map_or(0, |w| w.presenter.surface_bytes());
        let scale = self.window.as_ref().map_or(1.0, |w| w.window.scale_factor());
        let _ = writeln!(out, "ScalePercent {:.0}", scale * 100.0);
        let has_focus = self.window.as_ref().is_some_and(|w| w.window.has_focus());
        let _ = writeln!(out, "Focused {}", u8::from(has_focus));
        let _ = writeln!(out, "Surface {surface}");
        let _ = writeln!(out, "GlyphCache {}", self.glyphs.cache_bytes());
        self.ipc.script(Chore::Report(path.to_owned(), out));
    }
}

/// The text on the screen of the pane of `window`.
fn screen_text(window: &AppWindow) -> String {
    let mut screen = String::new();
    if let Some(view) = window.view.terminal() {
        view.screen_text(&mut screen);
    }
    screen
}

/// The text of every pane on screen in `window`.
fn panes_text(window: &AppWindow) -> String {
    let (mut all, mut screen) = (String::new(), String::new());
    for view in window.view.shown_panes() {
        view.screen_text(&mut screen);
        all.push_str(&screen);
    }
    all
}

/// Whether the pane of `window` has `text` on its screen.
fn shows(window: &AppWindow, text: &str) -> bool {
    screen_text(window).contains(text)
}
