//! The search bar in the window (`FR-TERM-015`, `docs/09` §5): keys, toggles, clicks and the
//! daemon's answers in, `Find` requests and what is shown out.

use std::time::Instant;

use ferrum_config::{Keybindings, Settings};
use ferrum_proto::{
    CellRef, CellWidth, Cursor, CursorShape, DaemonMessage, Damage, FindOutcome, Modes, RowBlock,
    SearchOptions, Snapshot, StableMatch, Style, TerminalModes, Text,
};
use ferrum_render::font::{Family, Fonts};
use ferrum_render::{Glyphs, Target};

use super::sidebar_tests::{SIZE, model};
use super::*;
use crate::input::{Key, KeyEvent, KeyState, Modifiers, NamedKey};
use crate::widgets::search_bar::Part;
use crate::widgets::{Click, PointerButton};
use crate::{Command, Keymap, Theme, Wake};

pub(super) const SESSION: SessionId = SessionId(1);
/// The stable line of the live screen's first row.
pub(super) const TOP: u64 = 500;
pub(super) const CTRL_SHIFT: Modifiers = Modifiers::CTRL.with(Modifiers::SHIFT);

pub(super) struct Window {
    pub(super) view: WindowView,
    pub(super) glyphs: Glyphs,
    /// The last `Find`: number, text and toggles.
    asked: Option<(u64, String, SearchOptions)>,
}

impl Window {
    pub(super) fn new(minor: u16) -> Self {
        let keymap = Keymap::new(Platform::Other, &Keybindings::default());
        let style = WindowStyle { platform: Platform::Other, titlebar: TitlebarStyle::Custom };
        let theme = Theme::ferrum_dark().unwrap();
        let mut view = WindowView::new(style, &Settings::default(), theme, keymap);
        view.set_protocol_minor(minor);
        let glyphs = Glyphs::new(Fonts::new(Family::Embedded, None).unwrap(), 3 << 20);
        let mut out = Vec::new();
        view.handle(&UiEvent::Resized { size: SIZE, scale_factor: 1.0 }, &mut out);
        view.set_model(model());
        view.prepare(&glyphs, &mut out).unwrap();
        let mut window = Self { view, glyphs, asked: None };
        let _none = window.daemon(&DaemonMessage::ScreenTop {
            session_id: SESSION,
            numbering: 0,
            line: TOP,
        });
        let _none = window.snapshot();
        window
    }

    /// The daemon sends the whole screen.
    pub(super) fn snapshot(&mut self) -> Vec<Action> {
        let viewport = self.view.terminal().unwrap().grid_size().unwrap();
        let mut rows = RowBlock::new();
        let cell = CellRef { text: "$", width: CellWidth::Single, style: Style::default() };
        rows.push_row(0, viewport.cols, [cell]).unwrap();
        self.daemon(&DaemonMessage::Snapshot(Snapshot {
            session_id: SESSION,
            viewport,
            cursor: Cursor {
                col: 2,
                row: 0,
                shape: CursorShape::Block,
                is_blinking: false,
                is_visible: true,
            },
            modes: TerminalModes { modes: Modes::default(), kitty_keyboard: 0 },
            title: Text::new(""),
            rows,
            has_more: false,
            history_rows: 0,
        }))
    }

    /// A window with the bar open and `text` typed.
    pub(super) fn searching(text: &'static str) -> Self {
        let mut window = Self::new(ferrum_proto::SEARCH_MINOR);
        let _opened = window.key("f", CTRL_SHIFT);
        let _typed = window.key(text, Modifiers::NONE);
        window
    }

    pub(super) fn note(&mut self, out: Vec<Action>) -> Vec<Action> {
        for action in &out {
            if let Action::Find { session: SESSION, request, query, options } = action {
                self.asked = Some((*request, query.clone(), *options));
            }
        }
        out
    }

    pub(super) fn event(&mut self, event: &UiEvent<'_>) -> Vec<Action> {
        let mut out = Vec::new();
        self.view.handle(event, &mut out);
        self.view.prepare(&self.glyphs, &mut out).unwrap();
        self.note(out)
    }

    pub(super) fn daemon(&mut self, message: &DaemonMessage) -> Vec<Action> {
        let mut out = Vec::new();
        self.view.apply(message, &mut out).unwrap();
        self.view.prepare(&self.glyphs, &mut out).unwrap();
        self.note(out)
    }

    pub(super) fn key(&mut self, text: &'static str, modifiers: Modifiers) -> Vec<Action> {
        self.event(&UiEvent::Key(KeyEvent::typed(text, modifiers)))
    }

    pub(super) fn named(&mut self, key: NamedKey, modifiers: Modifiers) -> Vec<Action> {
        self.event(&UiEvent::Key(KeyEvent::press(Key::Named(key), modifiers)))
    }

    pub(super) fn command(&mut self, command: Command) -> Vec<Action> {
        let mut out = Vec::new();
        self.view.command(command, &mut out);
        self.view.prepare(&self.glyphs, &mut out).unwrap();
        self.note(out)
    }

    /// The daemon answers the last `Find` with a three-column match on each of `lines`.
    pub(super) fn answer(&mut self, outcome: FindOutcome, lines: &[u64]) -> Vec<Action> {
        let request = self.asked.as_ref().unwrap().0;
        self.daemon(&matches(request, outcome, lines))
    }

    pub(super) fn output(&mut self) -> Vec<Action> {
        let mut rows = RowBlock::new();
        let cell = CellRef { text: "x", width: CellWidth::Single, style: Style::default() };
        let cols = self.view.terminal().unwrap().grid_size().unwrap().cols;
        rows.push_row(1, cols, [cell]).unwrap();
        self.daemon(&damage(rows))
    }

    pub(super) fn click(&mut self, part: Part) -> Vec<Action> {
        let panel = self.view.search.bar.as_ref().unwrap();
        let area = panel.rect();
        let point = (area.x..area.right())
            .map(|x| Point::new(x, area.y + area.height / 2))
            .find(|point| panel.hit(*point) == Some(part))
            .unwrap();
        let click = Click { button: PointerButton::Left, point, at: Instant::now() };
        let mut out = self.event(&UiEvent::PointerMoved(point));
        out.extend(self.event(&UiEvent::Button(click, ButtonState::Pressed)));
        out.extend(self.event(&UiEvent::Button(click, ButtonState::Released)));
        out
    }

    pub(super) fn label(&self) -> &str {
        self.view.search_label().unwrap()
    }

    pub(super) fn offset(&self) -> u32 {
        self.view.terminal().unwrap().offset()
    }

    pub(super) fn paint(&mut self, age: u8) -> (Vec<u32>, Vec<Rect>) {
        let mut pixels = vec![0; (SIZE.0 * SIZE.1) as usize];
        let mut target = Target::new(&mut pixels, SIZE.0, SIZE.1).unwrap();
        let damage = self.view.paint(&mut self.glyphs, &mut target, age).to_vec();
        (pixels, damage)
    }
}

fn matches(request: u64, outcome: FindOutcome, lines: &[u64]) -> DaemonMessage {
    let found = |line: &u64| StableMatch { line: *line, col: 0, end_line: *line, end_col: 3 };
    DaemonMessage::Matches {
        session_id: SESSION,
        request,
        numbering: 0,
        outcome,
        matches: ferrum_proto::List::new(lines.iter().map(found).collect()).unwrap(),
    }
}

pub(super) fn damage(rows: RowBlock) -> DaemonMessage {
    DaemonMessage::Damage(Damage {
        session_id: SESSION,
        rows,
        scroll_delta: 0,
        cursor: Cursor {
            col: 0,
            row: 1,
            shape: CursorShape::Block,
            is_blinking: false,
            is_visible: true,
        },
        modes: None,
        has_more: false,
    })
}

fn goes_to_the_program(out: &[Action]) -> bool {
    out.iter().any(|action| matches!(action, Action::Input { .. }))
}

fn wakes(out: &[Action]) -> usize {
    out.iter().filter(|action| matches!(action, Action::Wake(Wake::Search, _))).count()
}

#[test]
fn typing_searches_and_shows_the_newest_match() {
    let mut window = Window::searching("ab");
    assert_eq!(window.asked, Some((1, "ab".into(), SearchOptions::default())));
    assert_eq!(window.label(), "", "no answer yet");
    let out = window.answer(FindOutcome::Complete, &[100, 200, 300]);
    assert_eq!(window.label(), "1 of 3");
    let half = u32::from(window.view.terminal().unwrap().grid_size().unwrap().rows / 2);
    assert!(out.contains(&Action::Scroll { session: SESSION, offset: 200 + half }), "{out:?}");

    let out = window.key("c", Modifiers::NONE);
    assert!(!goes_to_the_program(&out));
    assert_eq!(window.asked.as_ref().unwrap().1, "abc");
    // The answer to the text before is late: it is not shown.
    window.daemon(&matches(1, FindOutcome::Complete, &[1]));
    assert_eq!(window.label(), "1 of 3");
    window.answer(FindOutcome::Truncated, &[100, 200]);
    assert_eq!(window.label(), "1 of 2+");

    window.command(Command::Find); // again: selects the text, so typing replaces it
    window.key("z", Modifiers::NONE);
    assert_eq!(window.asked.as_ref().unwrap().1, "z");
    window.named(NamedKey::Backspace, Modifiers::NONE);
    assert_eq!(window.label(), "", "an empty query finds nothing and says nothing");
    assert_eq!(window.asked.as_ref().unwrap().1, "", "and ends the search under way");
    window.key("y", Modifiers::NONE);
    window.answer(FindOutcome::Complete, &[100]);
    window.named(NamedKey::Backspace, Modifiers::NONE);
    assert_eq!(window.asked.as_ref().unwrap().1, "y", "there was none to end");
}

#[test]
fn next_and_previous_step_and_wrap() {
    let mut window = Window::searching("a");
    window.answer(FindOutcome::Complete, &[100, 200, 300]);
    window.named(NamedKey::Enter, Modifiers::NONE);
    assert_eq!(window.label(), "2 of 3", "Enter goes back in the history");
    window.named(NamedKey::Enter, Modifiers::SHIFT);
    assert_eq!(window.label(), "1 of 3");
    window.named(NamedKey::F(2), CTRL_SHIFT);
    assert_eq!(window.label(), "3 of 3", "past the newest: the oldest");
    window.named(NamedKey::F(3), CTRL_SHIFT);
    assert_eq!(window.label(), "1 of 3", "Find next goes the way of Enter");
    window.command(Command::FindNext);
    assert_eq!(window.label(), "2 of 3");
    window.command(Command::FindPrevious);
    window.click(Part::Older);
    assert_eq!(window.label(), "2 of 3");
    window.click(Part::Newer);
    assert_eq!(window.label(), "1 of 3");
}

#[test]
fn the_toggles_search_again_and_are_kept() {
    let mut window = Window::searching("a");
    window.key("a", CTRL_SHIFT);
    let case = SearchOptions { is_case_sensitive: true, is_regex: false };
    assert_eq!(window.asked, Some((2, "a".into(), case)));
    window.click(Part::Regex);
    let both = SearchOptions { is_case_sensitive: true, is_regex: true };
    assert_eq!(window.asked, Some((3, "a".into(), both)));
    window.answer(FindOutcome::InvalidPattern, &[]);
    assert_eq!(window.label(), "Invalid expression");
    window.key("b", Modifiers::NONE);
    window.answer(FindOutcome::Complete, &[]);
    assert_eq!(window.label(), "No results");

    window.click(Part::Close);
    assert_eq!(window.view.search_label(), None);
    window.command(Command::Find);
    window.key("q", Modifiers::NONE);
    assert_eq!(window.asked, Some((5, "q".into(), both)), "the next search keeps the toggles");
}

/// A program never sees a key of the bar; without the bar its shortcuts are the program's.
#[test]
fn the_bar_has_the_keyboard_until_esc() {
    let mut window = Window::searching("a");
    window.answer(FindOutcome::Complete, &[100, 300]);
    let offset = window.offset();
    for (key, state) in [
        (NamedKey::Escape, KeyState::Pressed),
        (NamedKey::Escape, KeyState::Repeated),
        (NamedKey::Escape, KeyState::Released),
    ] {
        let event = KeyEvent { state, ..KeyEvent::press(Key::Named(key), Modifiers::NONE) };
        let out = window.event(&UiEvent::Key(event));
        assert!(!goes_to_the_program(&out), "{state:?}");
    }
    assert_eq!(window.view.search_label(), None);
    assert_eq!(window.view.terminal().unwrap().offset(), offset, "the place found stays");
    assert!(goes_to_the_program(&window.named(NamedKey::F(3), CTRL_SHIFT)));
    assert!(goes_to_the_program(&window.key("a", CTRL_SHIFT)));
}

/// However the bar goes, the daemon stops looking for what nobody waits for.
#[test]
fn closing_the_bar_ends_the_search_under_way() {
    type Way = fn(&mut Window) -> Vec<Action>;
    let ways: [Way; 3] = [
        |window| window.named(NamedKey::Escape, Modifiers::NONE),
        |window| window.click(Part::Close),
        |window| {
            let model = Model { focused: None, ..window.view.model().clone() };
            window.view.set_model(model);
            window.event(&UiEvent::PointerLeft)
        },
    ];
    for close in ways {
        let mut window = Window::searching("a");
        close(&mut window);
        assert_eq!(window.view.search_label(), None);
        assert_eq!(window.asked.as_ref().unwrap().1, "");

        let mut window = Window::searching("a");
        window.answer(FindOutcome::Complete, &[100]);
        close(&mut window);
        assert_eq!(window.asked.as_ref().unwrap().1, "a", "it was over");
    }
}

#[test]
fn tab_reaches_every_control_and_space_runs_it() {
    let mut window = Window::searching("a");
    let mut seen = Vec::new();
    for _ in 0..6 {
        window.named(NamedKey::Tab, Modifiers::NONE);
        seen.push(window.view.search.bar.as_ref().unwrap().state.focused.unwrap());
    }
    let order = [Part::Case, Part::Regex, Part::Older, Part::Newer, Part::Close, Part::Query];
    assert_eq!(seen, order);
    window.named(NamedKey::Tab, Modifiers::NONE);
    window.key(" ", Modifiers::NONE);
    assert!(window.asked.as_ref().unwrap().2.is_case_sensitive);
    assert_eq!(window.asked.as_ref().unwrap().1, "a", "the space is not text");
}

#[test]
fn shortcuts_with_a_modifier_still_run_and_paste_goes_to_the_query() {
    let mut window = Window::searching("a");
    let out = window.key("t", CTRL_SHIFT);
    assert!(out.contains(&Action::Command(Command::NewSession)), "{out:?}");
    let out = window.key("v", CTRL_SHIFT);
    let asked = window.view.ime_input().unwrap().id();
    assert!(out.contains(&Action::PasteText(asked)));
    let mut out = Vec::new();
    window.view.paste_text(asked, "b\nc", &mut out);
    window.note(out);
    assert_eq!(window.asked.as_ref().unwrap().1, "ab c");
    window.event(&UiEvent::Preedit("に"));
    window.event(&UiEvent::Commit("日"));
    assert_eq!(window.asked.as_ref().unwrap().1, "ab c日");
    let area = window.view.ime_area().unwrap();
    assert_eq!(area, window.view.search.bar.as_ref().unwrap().query_rect());
}

/// Output while a search is open looks again after `search_refresh_ms`, once; with no output, or
/// no search, nothing wakes the window (`AC-PERF-06`).
#[test]
fn output_refreshes_the_matches_at_a_bounded_pace() {
    let mut window = Window::new(ferrum_proto::SEARCH_MINOR);
    assert_eq!(wakes(&window.output()), 0, "no search");
    window.command(Command::Find);
    assert_eq!(wakes(&window.output()), 0, "no query");
    window.key("a", Modifiers::NONE);
    assert_eq!(wakes(&window.output()), 0, "the search under way is answered first");
    assert_eq!(wakes(&window.answer(FindOutcome::Complete, &[100, 300])), 1);
    assert_eq!(wakes(&window.output()), 0, "one timer");
    let offset = window.offset();

    let mut out = Vec::new();
    window.view.wake(Wake::Search, &mut out);
    window.note(out);
    assert_eq!(window.asked.as_ref().unwrap().0, 2);
    // The current match went out of the history: the one after it is current, nothing scrolls.
    let out = window.answer(FindOutcome::Complete, &[310, 320]);
    assert_eq!((window.label(), window.offset()), ("2 of 2", offset));
    assert_eq!(wakes(&out), 0, "no output since");
    window.named(NamedKey::Escape, Modifiers::NONE);
    let mut out = Vec::new();
    window.view.wake(Wake::Search, &mut out);
    assert!(out.is_empty(), "a late timer does nothing");
}

#[test]
fn an_older_daemon_gets_no_search() {
    let mut window = Window::new(ferrum_proto::SEARCH_MINOR - 1);
    window.command(Command::Find);
    assert_eq!(window.view.search_label(), None);
    assert_eq!(window.view.notice.as_deref(), Some(crate::strings::SEARCH_UNSUPPORTED));
}

#[test]
fn the_bar_closes_when_another_session_gets_the_keyboard() {
    let mut window = Window::searching("a");
    let model = Model { focused: None, ..window.view.model().clone() };
    window.view.set_model(model);
    window.view.prepare(&window.glyphs, &mut Vec::new()).unwrap();
    assert_eq!(window.view.search_label(), None);
}

/// The bar is damage while it is open, and what it covered is repainted once it is gone, in every
/// buffer of the window.
#[test]
#[cfg_attr(miri, ignore = "tiny-skia, as the other paint tests")]
fn the_bar_paints_over_the_pane_and_leaves_nothing_behind() {
    let mut window = Window::new(ferrum_proto::SEARCH_MINOR);
    let (clean, _) = window.paint(0);
    window.command(Command::Find);
    let rect = window.view.search.bar.as_ref().unwrap().rect();
    let pane = window.view.terminal().unwrap().pane();
    assert!(rect.right() <= pane.right() && rect.y >= pane.y, "{rect:?} in {pane:?}");
    let (open, damage) = window.paint(1);
    assert!(damage.contains(&rect));
    assert_ne!(open, clean);
    window.paint(1);
    window.named(NamedKey::Escape, Modifiers::NONE);
    for age in [1, 2] {
        // Painted into an empty buffer: only a full repaint gives the clean window.
        assert_eq!(window.paint(age).0, clean, "age {age}");
    }
}

#[test]
fn a_narrow_pane_keeps_the_query() {
    let mut window = Window::searching("a");
    window.answer(FindOutcome::Complete, &[100]);
    window.event(&UiEvent::Resized { size: (420, 300), scale_factor: 1.0 });
    let panel = window.view.search.bar.as_ref().unwrap();
    let pane = window.view.terminal().unwrap().pane();
    assert!(panel.rect().x >= pane.x && panel.rect().right() <= pane.right());
    assert!(panel.query_rect().width > 0);
}

/// `docs/09` §12: what was typed while the daemon was away is asked of the one that is back.
#[test]
fn a_search_without_an_answer_is_asked_again_after_a_reconnect() {
    let mut window = Window::searching("a");
    let _typed = window.key("b", Modifiers::NONE);
    window.view.disconnected();
    let out = window.daemon(&DaemonMessage::Synced);
    let asked = |out: &[Action]| out.iter().filter(|a| matches!(a, Action::Find { .. })).count();
    assert_eq!(asked(&out), 1);
    assert_eq!(window.asked.as_ref().unwrap().1, "ab");
    let _answer = window.answer(FindOutcome::Complete, &[TOP]);
    assert_eq!(asked(&window.daemon(&DaemonMessage::Synced)), 0, "this one was answered");
}
