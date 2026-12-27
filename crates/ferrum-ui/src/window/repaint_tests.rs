//! Repainting only what changed (`docs/02` §6) shows what a whole repaint shows: two windows go
//! through the same random steps; one paints into a presenter's buffers by their age, the other
//! paints every pixel of a new buffer. The steps are generated from fixed seeds.

use std::time::Instant;

use ferrum_config::Settings;
use ferrum_project::{Axis, Layout, SessionKey, Side};
use ferrum_proto::{
    CellRef, CellWidth, Cursor, CursorShape, DaemonMessage, Damage, Modes, RowBlock,
    SelectionShape, SelectionSpan, SessionId, Snapshot, Style, TerminalModes, Text,
};
use ferrum_render::{Rgb, Target};

use super::pane_tests::{Pane, press, side_by_side};
use super::*;
use crate::action::{Command, Direction, Wake};
use crate::input::{Key, KeyEvent, NamedKey};
use crate::model::{SessionState, SetAsideFile};
use crate::panes::Placement;
use crate::widgets::{Click, PointerButton};

/// Two window sizes: room for the sidebar, two panes and their cards.
const SIZES: [(u32, u32); 2] = [(640, 400), (700, 360)];
/// Steps of a series.
const STEPS: usize = 250;
/// Series, each from its own seed, for each kind of presenter.
const SEEDS: u64 = 6;
/// A color no theme paints: what a buffer of unknown contents holds.
const GARBAGE: u32 = 0x00FF_00FF;
const SESSIONS: [SessionId; 2] = [SessionId(1), SessionId(2)];

/// A fixed sequence (`SplitMix64`).
struct Random(u64);

impl Random {
    fn below(&mut self, end: u32) -> u32 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = (self.0 ^ (self.0 >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        u32::try_from((z ^ (z >> 31)) % u64::from(end)).unwrap()
    }

    fn cell(&mut self, end: u16) -> u16 {
        u16::try_from(self.below(u32::from(end.max(1)))).unwrap()
    }

    fn is(&mut self) -> bool {
        self.below(2) == 0
    }
}

/// How a platform gives out its buffers.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Buffers {
    /// Up to three, never the one shown (macOS, `ferrum-platform` `present/macos.rs`).
    Swapped,
    /// One, painted in place.
    Single,
}

/// The window's buffers, and what the screen shows of them.
struct Screen {
    kind: Buffers,
    /// Each with the presentation that last showed it; `None`: unknown contents.
    buffers: [(Vec<u32>, Option<u64>); 3],
    front: usize,
    shown: u64,
    /// What a compositor that copies only the damage shows.
    copied: Vec<u32>,
    size: (u32, u32),
}

impl Screen {
    fn new(kind: Buffers, size: (u32, u32)) -> Self {
        let blank = vec![GARBAGE; (size.0 * size.1) as usize];
        let buffers = std::array::from_fn(|_| (blank.clone(), None));
        Self { kind, buffers, front: 0, shown: 0, copied: blank, size }
    }

    /// The buffer to paint: usually the one shown last of the free ones, as the presenter
    /// chooses, else the older one (the compositor still reads the other).
    fn next(&self, random: &mut Random) -> usize {
        if self.kind == Buffers::Single {
            return 0;
        }
        let mut free: Vec<usize> = (0..3).filter(|index| *index != self.front).collect();
        free.sort_by_key(|index| std::cmp::Reverse(self.buffers[*index].1));
        free[usize::from(random.below(4) == 0)]
    }

    fn present(&mut self, pane: &mut Pane, index: usize) {
        let (pixels, at) = &mut self.buffers[index];
        let age = at.map_or(0, |at| u8::try_from(self.shown - at + 1).unwrap_or(u8::MAX));
        let mut target = Target::new(pixels, self.size.0, self.size.1).unwrap();
        let damage = pane.view.paint(&mut pane.glyphs, &mut target, age);
        if damage.iter().all(Rect::is_empty) {
            return; // the presenter shows nothing: the shown frame stays
        }
        self.shown += 1;
        *at = Some(self.shown);
        self.front = index;
        for rect in damage {
            for y in rect.y..rect.bottom().min(self.size.1) {
                let line = |x: u32| (y * self.size.0 + x.min(self.size.0)) as usize;
                let line = line(rect.x)..line(rect.right());
                self.copied[line.clone()].copy_from_slice(&pixels[line]);
            }
        }
    }

    /// Where the first pixel is that differs from `whole`.
    fn difference(&self, whole: &[u32]) -> Option<String> {
        let width = self.size.0 as usize;
        [("shown", &self.buffers[self.front].0), ("copied", &self.copied)].into_iter().find_map(
            |(name, pixels)| {
                let at = pixels.iter().zip(whole).position(|(a, b)| a != b)?;
                let (x, y) = (at % width, at / width);
                Some(format!("{name}: {:06x} at {x},{y}, not {:06x}", pixels[at], whole[at]))
            },
        )
    }
}

/// The two windows.
struct Twins {
    partial: Pane,
    whole: Pane,
    screen: Screen,
    size: (u32, u32),
}

impl Twins {
    fn new(kind: Buffers) -> Self {
        Self::with(kind, SIZES[0], &Settings::default(), &side_by_side())
    }

    fn with(kind: Buffers, size: (u32, u32), settings: &Settings, layout: &Layout) -> Self {
        let pane = || {
            let mut pane = Pane::with(settings, size, Some(layout.clone()));
            pane.view.set_protocol_minor(ferrum_proto::PROTOCOL_VERSION.minor); // or the find bar never opens
            pane
        };
        Self { partial: pane(), whole: pane(), screen: Screen::new(kind, size), size }
    }

    fn each(&mut self, step: impl Fn(&mut Pane)) {
        step(&mut self.partial);
        step(&mut self.whole);
    }

    fn event(&mut self, event: &UiEvent<'_>) {
        self.each(|pane| drop(pane.event(event)));
    }

    fn apply(&mut self, message: &DaemonMessage) {
        self.each(|pane| {
            let _needs_frame = pane.view.apply(message, &mut Vec::new()).unwrap();
        });
    }

    fn model(&mut self, edit: impl Fn(&mut Model)) {
        self.each(|pane| {
            let mut model = pane.view.model().clone();
            edit(&mut model);
            pane.view.set_model(model);
        });
    }

    fn click(&mut self, point: Point) {
        let click = Click { button: PointerButton::Left, point, at: Instant::now() };
        self.event(&UiEvent::PointerMoved(point));
        self.event(&UiEvent::Button(click, ButtonState::Pressed));
        self.event(&UiEvent::Button(click, ButtonState::Released));
    }

    /// Paints both; what differs, if anything.
    fn paint(&mut self, random: &mut Random) -> Option<String> {
        self.paint_into(self.screen.next(random))
    }

    /// The same, the one that paints by age into buffer `index`.
    fn paint_into(&mut self, index: usize) -> Option<String> {
        self.each(|pane| pane.view.prepare(&pane.glyphs, &mut Vec::new()).unwrap());
        let size = self.size;
        self.screen.present(&mut self.partial, index);
        let mut whole = vec![GARBAGE; (size.0 * size.1) as usize];
        let mut target = Target::new(&mut whole, size.0, size.1).unwrap();
        self.whole.view.paint(&mut self.whole.glyphs, &mut target, 0);
        self.screen.difference(&whole)
    }

    fn cursor(&self, session: SessionId, random: &mut Random) -> Cursor {
        let size = self.whole.view.pane_view(session).and_then(TerminalView::grid_size);
        let (cols, rows) = size.map_or((1, 1), |size| (size.cols, size.rows));
        // Mostly near the top: the steps meet on the same rows.
        let rows = if random.is() { rows } else { rows.min(3) };
        let shapes = [CursorShape::Block, CursorShape::Underline, CursorShape::Bar];
        Cursor {
            col: random.cell(cols),
            row: random.cell(rows),
            shape: shapes[random.below(3) as usize],
            is_blinking: random.is(),
            is_visible: random.below(4) != 0,
        }
    }

    /// Program output: up to two rows, a scroll, both or neither, and the cursor.
    fn output(&mut self, session: SessionId, random: &mut Random) {
        let cursor = self.cursor(session, random);
        let scrolls = [0, 0, 1, 2, -1];
        let mut rows = RowBlock::new();
        for y in 0..random.cell(3) {
            push_row(&mut rows, cursor.row.saturating_add(y), random);
        }
        self.apply(&DaemonMessage::Damage(Damage {
            session_id: session,
            rows,
            cursor,
            scroll_delta: scrolls[random.below(5) as usize],
            modes: None,
            has_more: false,
        }));
    }

    /// The screen of `session` anew, as after an attachment.
    fn snapshot(&mut self, session: SessionId, random: &mut Random) {
        let size = self.whole.view.pane_view(session).and_then(TerminalView::grid_size);
        let Some(viewport) = size else { return };
        let mut rows = RowBlock::new();
        (0..random.cell(5).min(viewport.rows)).for_each(|y| push_row(&mut rows, y, random));
        let modes = [Modes::default(), Modes::default(), Modes::ALT_SCREEN, Modes::REVERSE_VIDEO];
        let modes = modes[random.below(4) as usize];
        self.apply(&DaemonMessage::Snapshot(Snapshot {
            session_id: session,
            viewport,
            cursor: self.cursor(session, random),
            modes: TerminalModes { modes, kitty_keyboard: 0 },
            title: Text::default(),
            rows,
            has_more: false,
            history_rows: 0,
        }));
    }

    /// The scrollback: its length, and one row.
    fn history(&mut self, session: SessionId, random: &mut Random) {
        let mut rows = RowBlock::new();
        push_row(&mut rows, random.cell(4), random);
        let total = random.below(60);
        let line = u64::from(total) + 5;
        self.apply(&DaemonMessage::ScreenTop { session_id: session, numbering: 0, line });
        let window = DaemonMessage::HistoryWindow {
            session_id: session,
            start: 0,
            total,
            rows,
            has_more: false,
        };
        self.apply(&window);
    }

    fn select(&mut self, session: SessionId, random: &mut Random) {
        let mut point =
            || ferrum_proto::Point { line: i32::from(random.cell(4)), col: random.cell(20) };
        let (start, end) = (point(), point());
        let span =
            random.is().then_some(SelectionSpan { start, end, shape: SelectionShape::Linear });
        self.apply(&DaemonMessage::Selection { session_id: session, span });
    }

    /// The program of the first session ends, or runs again.
    fn end_or_restart(&mut self) {
        self.model(|model| {
            let entry = &mut model.projects[0].sessions[0];
            let is_running = entry.state == SessionState::Running;
            entry.state = if is_running { SessionState::Exited } else { SessionState::Running };
            entry.chips.exit_code = is_running.then_some(3);
        });
    }

    fn point(&self, random: &mut Random) -> Point {
        let (width, height) = self.size;
        Point::new(random.below(width), random.below(height))
    }

    fn resize(&mut self) {
        self.size = if self.size == SIZES[0] { SIZES[1] } else { SIZES[0] };
        let size = self.size;
        self.screen = Screen::new(self.screen.kind, size);
        self.event(&UiEvent::Resized { size, scale_factor: 1.0 });
    }

    /// Something the program, the daemon or a timer does. Its name is for the failure message.
    fn outside(&mut self, random: &mut Random) -> &'static str {
        let session = SESSIONS[random.below(2) as usize];
        match random.below(16) {
            14 => {
                self.each(|pane| {
                    let _changed = pane.view.timer(1_000);
                });
                "tooltip"
            }
            13 => (self.each(|pane| pane.view.animate(&mut Vec::new())), "shake").1,
            0..=4 => (self.output(session, random), "output").1,
            5 | 6 => {
                self.each(|pane| {
                    let _changed = pane.view.blink();
                });
                "blink"
            }
            7 => (self.snapshot(session, random), "snapshot").1,
            8 => (self.history(session, random), "history").1,
            9 => (self.end_or_restart(), "end or restart").1,
            10 => (self.each(|pane| pane.view.ring(session, &mut Vec::new())), "bell").1,
            11 => {
                let wakes = [Wake::Bell, Wake::Scrollbar, Wake::Spinner, Wake::Marks];
                let wake = wakes[random.below(4) as usize];
                (self.each(|pane| pane.view.wake(wake, &mut Vec::new())), "timer").1
            }
            12 => (self.select(session, random), "selection").1,
            _ => {
                let kind = random.below(5);
                self.model(|model| match kind {
                    0 => model.status.memory_bytes = Some(38 << 20),
                    1 => model.is_connected = !model.is_connected,
                    2 if !model.set_aside.is_empty() => model.set_aside.clear(),
                    2 => {
                        let (path, backup) = ("/d/a.toml".into(), "a.bak".into());
                        model.set_aside = vec![SetAsideFile { path, backup }];
                    }
                    3 => model.projects[0].sessions[1].chips.is_busy ^= true,
                    _ => model.projects[0].color = Rgb::new(9, 90, 200),
                });
                "model"
            }
        }
    }

    /// Something the user does.
    fn user(&mut self, random: &mut Random) -> &'static str {
        let key = |key| UiEvent::Key(KeyEvent::press(Key::Named(key), Modifiers::NONE));
        match random.below(15) {
            13 => {
                (self.each(|pane| pane.view.command(Command::PassThrough, &mut Vec::new())), "mode")
                    .1
            }
            12 => (self.event(&UiEvent::Key(press(Command::SplitRight))), "split").1,
            0 | 1 => (self.event(&UiEvent::Focus(WindowFocus::Focused)), "focus").1,
            2 => (self.event(&UiEvent::Focus(WindowFocus::Unfocused)), "focus lost").1,
            3 => (self.event(&UiEvent::PointerMoved(self.point(random))), "pointer").1,
            4 => (self.click(self.point(random)), "click").1,
            5 => {
                let lines = if random.is() { 3.0 } else { -2.0 };
                (self.event(&UiEvent::Wheel(WheelDelta::Lines(lines))), "wheel").1
            }
            6 => (self.event(&UiEvent::Preedit(if random.is() { "ka" } else { "" })), "IME").1,
            7 => (self.event(&key(NamedKey::Escape)), "escape").1,
            8 => (self.event(&UiEvent::Key(press(Command::CommandPalette))), "palette").1,
            9 => (self.event(&UiEvent::Key(press(Command::ZoomPane))), "zoom").1,
            10 => (self.event(&UiEvent::Key(press(Command::Find))), "find").1,
            11 => {
                (self.each(|pane| pane.view.notify(&Notice::LinkRefused("x:".into()))), "notice").1
            }
            _ if random.below(6) == 0 => (self.resize(), "resize").1,
            _ => (self.event(&UiEvent::Key(press(Command::ToggleSidebar))), "sidebar").1,
        }
    }
}

/// A row of a few words; also an empty one.
fn push_row(rows: &mut RowBlock, y: u16, random: &mut Random) {
    let text = ["$", "a", "gg", "\u{65e5}", " "][random.below(5) as usize];
    let width = if text == "\u{65e5}" { CellWidth::Double } else { CellWidth::Single };
    let count = random.below(6) as usize;
    let cell = CellRef { text, width, style: Style::default() };
    rows.push_row(y, 40, std::iter::repeat_n(cell, count)).unwrap();
}

/// Steps from `seed`, a frame after each one or two.
fn series(kind: Buffers, seed: u64) {
    let (mut random, mut twins) = (Random(seed), Twins::new(kind));
    let mut steps = Vec::new();
    for session in SESSIONS {
        twins.snapshot(session, &mut random);
    }
    for _ in 0..STEPS {
        steps.push(match random.below(5) {
            0 => "nothing",
            1..=3 => twins.outside(&mut random),
            _ => twins.user(&mut random),
        });
        if random.below(4) != 0 {
            let difference = twins.paint(&mut random);
            let last = &steps[steps.len().saturating_sub(8)..];
            assert_eq!(difference, None, "{kind:?}, seed {seed}, after {last:?}");
            steps.push("|");
        }
    }
}

#[test]
#[cfg(not(miri))] // tiny-skia, as the other paint tests
fn partial_repaints_show_what_a_whole_repaint_shows() {
    for seed in 0..SEEDS {
        series(Buffers::Swapped, seed);
        series(Buffers::Single, seed);
    }
}

/// Shows what `cover` puts over a pane, and scrolls the text of both panes under it line by line,
/// down and up again, each line another text: rows moved in a buffer must not take what lay over them along.
fn scrolls_under(mut twins: Twins, what: &str, cover: impl Fn(&mut Pane)) {
    let mut random = Random(0);
    for session in SESSIONS {
        let size = twins.whole.view.pane_view(session).unwrap().grid_size().unwrap();
        twins.apply(&tests::snapshot(session, size, Modes::default()));
        twins.apply(&scrolled(session, size, (0, 0)));
    }
    assert_eq!(twins.paint(&mut random), None);
    twins.each(cover);
    twins.each(|pane| pane.view.prepare(&pane.glyphs, &mut Vec::new()).unwrap());
    for (line, delta) in [(1, 1), (2, 1), (3, 1), (2, -1), (1, -1), (0, -1), (1, 1)] {
        assert_eq!(twins.paint(&mut random), None, "{what}, line {line}, {delta}");
        for session in SESSIONS {
            let size = twins.whole.view.pane_view(session).unwrap().grid_size().unwrap();
            twins.apply(&scrolled(session, size, (line, delta)));
        }
        assert_eq!(twins.paint(&mut random), None, "{what}, line {line}, {delta}");
    }
}

/// A screen of numbered lines, the first of which is `line`: after a scroll by `delta` rows the new
/// row, else every one.
fn scrolled(
    session: SessionId,
    size: ferrum_proto::Viewport,
    (line, delta): (u16, i32),
) -> DaemonMessage {
    let mut rows = RowBlock::new();
    let new = match delta {
        0 => 0..size.rows,
        1 => size.rows - 1..size.rows,
        _ => 0..1,
    };
    for y in new {
        let text = format!("{}", (y + line) % 10);
        let cell = CellRef { text: &text, width: CellWidth::Single, style: Style::default() };
        rows.push_row(y, size.cols, std::iter::repeat_n(cell, usize::from(size.cols))).unwrap();
    }
    let DaemonMessage::Damage(damage) = cursor_at(0) else { unreachable!() };
    DaemonMessage::Damage(Damage { session_id: session, rows, scroll_delta: delta, ..damage })
}

#[test]
#[cfg(not(miri))]
fn what_lies_over_the_text_stays_where_it_is_while_it_scrolls() {
    let twins = || Twins::new(Buffers::Swapped);
    scrolls_under(twins(), "nothing", |_| ());
    scrolls_under(twins(), "the find bar", |pane| {
        let _opened = pane.event(&UiEvent::Key(press(Command::Find)));
        assert!(pane.view.search.bar.is_some());
    });
    scrolls_under(twins(), "the `…` of a pane", |pane| {
        let rect = pane.frame(1).rect;
        let _over = pane.event(&UiEvent::PointerMoved(Point::new(rect.x + 40, rect.y + 40)));
        assert!(pane.view.more_button().is_some());
    });
    scrolls_under(twins(), "the card of files", |pane| {
        let (path, backup) = ("/d/a.toml".into(), "a.bak".into());
        let set_aside = vec![SetAsideFile { path, backup }];
        pane.view.set_model(Model { set_aside, ..pane.view.model().clone() });
    });
    scrolls_under(twins(), "the drop zone", |pane| {
        let below = Placement::Beside(Direction::Down);
        pane.view.pane_state.drop = Some((SESSIONS[1], SESSIONS[0], below));
    });
    for refusal in [pane_state::Refusal::Shaking(0), pane_state::Refusal::Marked] {
        scrolls_under(twins(), "the border", |pane| pane.view.pane_state.refusal = Some(refusal));
    }
}

/// `docs/09` §12: the panel with the whole text of an ended session lies over the pane beside it.
#[test]
#[cfg(not(miri))]
fn the_text_of_an_ended_session_stays_over_the_text_beside_it() {
    let mut layout = Layout::Pane { session: SessionKey(1) };
    assert!(layout.split(SessionKey(1), SessionKey(2), Axis::Vertical, Side::After));
    let size = (1_000, 330);
    let twins = Twins::with(Buffers::Swapped, size, &Settings::default(), &layout);
    scrolls_under(twins, "the panel", |pane| {
        let _asked = ended_tests::change(pane, |entry| {
            entry.state = SessionState::Failed;
            let (reason, command) = ("no such file, again ".repeat(9), "fihs".to_owned());
            entry.details.start_failure = Some(crate::model::StartFailure { reason, command });
        });
        let (_, details) = pane.view.ended_details().expect("no room in the pane");
        assert!(!details.rect.intersect(&pane.frame(2).rect).is_empty(), "over the other pane");
    });
}

/// The bar has the whole height of the pane and a background of its own, so also one wider than the
/// padding, over the text, takes nothing along.
#[test]
#[cfg(not(miri))]
fn a_wide_scrollbar_stays_over_the_text() {
    let mut settings = Settings::default();
    settings.appearance.padding_x = ferrum_config::PaddingX::new(0).unwrap();
    settings.appearance.chrome.scrollbar_width = ferrum_config::ScrollbarWidth::new(16).unwrap();
    let twins = Twins::with(Buffers::Swapped, SIZES[0], &settings, &side_by_side());
    scrolls_under(twins, "the bar", |pane| {
        let session_id = SESSIONS[0];
        let top = DaemonMessage::ScreenTop { session_id, numbering: 0, line: 90 };
        for message in [top, cursor_at(0)] {
            let _needs_frame = pane.view.apply(&message, &mut Vec::new()).unwrap();
        }
        let area = pane.view.pane_view(session_id).unwrap().pane();
        let asked = pane.event(&UiEvent::PointerMoved(Point::new(area.right() - 12, area.y + 9)));
        let request = asked.iter().find_map(|action| match action {
            Action::ListPrompts { request, .. } => Some(*request),
            _ => None,
        });
        let (request, previous, next) = (request.expect("its marks"), None, None);
        let (numbering, first_line, lines) = (0, 0, ferrum_proto::List::default());
        let marks = DaemonMessage::Prompts {
            session_id,
            request,
            numbering,
            first_line,
            previous,
            next,
            lines,
        };
        let is_shown = pane.view.apply(&marks, &mut Vec::new()).unwrap();
        assert!(is_shown);
    });
}

/// A frame that only moves the cursor of the first session to `row`.
fn cursor_at(row: u16) -> DaemonMessage {
    let (shape, is_blinking) = (CursorShape::Block, true);
    DaemonMessage::Damage(Damage {
        session_id: SESSIONS[0],
        rows: RowBlock::new(),
        cursor: Cursor { col: 1, row, shape, is_blinking, is_visible: true },
        scroll_delta: 0,
        modes: None,
        has_more: false,
    })
}

/// A cursor that comes back was already in the buffer to paint, so nothing was presented.
#[test]
#[cfg(not(miri))]
fn a_blinking_cursor_goes_and_comes_back_with_buffers_in_turn() {
    let (mut random, mut twins) = (Random(0), Twins::new(Buffers::Swapped));
    twins.snapshot(SESSIONS[0], &mut random);
    twins.apply(&cursor_at(1));
    for frame in 0..8 {
        assert_eq!(twins.paint(&mut random), None, "frame {frame}");
        assert_eq!(twins.screen.shown, frame + 1, "each half of the blink is presented");
        twins.each(|pane| assert!(pane.view.blink()));
    }
}

/// The stale cursor of `PROGRESS.md`: a frame that was not presented was counted, so the oldest
/// buffer was taken for a newer one and kept the cursor (and the memory) it had.
#[test]
#[cfg(not(miri))]
fn a_frame_that_is_not_presented_does_not_age_the_buffers() {
    let mut twins = Twins::new(Buffers::Swapped);
    twins.snapshot(SESSIONS[0], &mut Random(0));
    for (index, row, megabytes) in [(0, 1, 10), (1, 2, 40), (2, 2, 40), (1, 2, 40)] {
        twins.apply(&cursor_at(row));
        twins.model(|model| model.status.memory_bytes = Some(megabytes << 20));
        assert_eq!(twins.paint_into(index), None);
    }
    assert_eq!(twins.screen.shown, 3, "nothing changed in the last one");
    twins.model(|model| model.projects[0].sessions[1].chips.is_busy = true);
    assert_eq!(twins.paint_into(0), None);
}

/// The shake moves the border over the padding, which is the pane's color, and leaves nothing.
#[test]
#[cfg(not(miri))]
fn a_shake_in_reverse_video_leaves_no_border_behind() {
    let mut twins = Twins::new(Buffers::Swapped);
    let viewport = twins.whole.view.pane_view(SESSIONS[0]).unwrap().grid_size().unwrap();
    twins.apply(&tests::snapshot(SESSIONS[0], viewport, Modes::REVERSE_VIDEO));
    let mut random = Random(0);
    assert_eq!(twins.paint(&mut random), None);
    twins.each(|pane| pane.view.pane_state.refusal = Some(pane_state::Refusal::Shaking(0)));
    assert_eq!(twins.paint(&mut random), None);
    let frame = twins.whole.frame(1).rect;
    let at = ((frame.y + frame.height / 2) * SIZES[0].0 + frame.x) as usize;
    let background = twins.whole.view.pane_view(SESSIONS[0]).unwrap().background();
    assert_ne!(background, twins.whole.view.panes.background());
    assert_eq!(twins.screen.copied[at], background.pixel(), "where the border was");
    while twins.whole.view.pane_state.refusal.is_some() {
        twins.each(|pane| pane.view.animate(&mut Vec::new()));
        assert_eq!(twins.paint(&mut random), None);
    }
    assert_eq!(twins.paint(&mut random), None, "nor in the other buffer");
}

#[test]
#[cfg(not(miri))]
fn a_lost_frame_is_painted_again() {
    let mut pane = Pane::new(SIZES[0], None);
    let (width, height) = SIZES[0];
    let mut pixels = vec![0; (width * height) as usize];
    let mut paint = |pane: &mut Pane| {
        let mut target = Target::new(&mut pixels, width, height).unwrap();
        pane.view.paint(&mut pane.glyphs, &mut target, 1).len()
    };
    let whole = paint(&mut pane);
    assert_eq!(paint(&mut pane), 0);
    pane.view.frame_lost();
    assert_eq!(paint(&mut pane), whole);
}

/// What lies over a terminal has a background of its own, so output under it repaints its rows
/// only, not the whole window.
#[test]
#[cfg(not(miri))]
fn output_beside_the_find_bar_repaints_little() {
    let mut pane = Pane::new(SIZES[0], None);
    pane.view.set_protocol_minor(ferrum_proto::PROTOCOL_VERSION.minor);
    let viewport = pane.view.pane_view(SESSIONS[0]).unwrap().grid_size().unwrap();
    let snapshot = tests::snapshot(SESSIONS[0], viewport, Modes::default());
    let _needs_frame = pane.view.apply(&snapshot, &mut Vec::new()).unwrap();
    let _opened = pane.event(&UiEvent::Key(press(Command::Find)));
    assert!(pane.view.search.bar.is_some());
    let mut pixels = vec![0; (SIZES[0].0 * SIZES[0].1) as usize];
    let mut paint = |pane: &mut Pane, age| {
        pane.view.prepare(&pane.glyphs, &mut Vec::new()).unwrap();
        let mut target = Target::new(&mut pixels, SIZES[0].0, SIZES[0].1).unwrap();
        pane.view.paint(&mut pane.glyphs, &mut target, age).to_vec()
    };
    let _whole = paint(&mut pane, 0);
    let _settled = paint(&mut pane, 1);
    let _needs_frame = pane.view.apply(&cursor_at(9), &mut Vec::new()).unwrap();
    let damage = paint(&mut pane, 1);
    let area: u32 = damage.iter().map(|rect| rect.width * rect.height).sum();
    assert!(!damage.is_empty() && area < SIZES[0].0 * SIZES[0].1 / 4, "{damage:?}");
}
