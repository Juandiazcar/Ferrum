//! Splits in the window without a window (`AC-UI-01`: split, resize, zoom and moving panes,
//! `FR-UI-004`, `docs/09` §4): events in, actions out.

use std::time::{Duration, Instant};

use ferrum_config::{Keybindings, Settings};
use ferrum_project::{Axis, Layout, SessionKey, Side};
use ferrum_proto::SessionId;
use ferrum_render::Glyphs;
use ferrum_render::font::{Family, Fonts};

use super::sidebar_tests::{model, row_center, session};
use super::*;
use crate::input::{Key, KeyEvent, Modifiers, NamedKey};
use crate::layout::ResizeEdge;
use crate::layout::panes::Frame;
use crate::widgets::sidebar::SidebarRow;
use crate::widgets::{Click, PointerButton};
use crate::{Command, CursorIcon, Direction, Keymap, Placement, Theme};

/// 1 | 2, each half of the terminal area.
pub(super) fn side_by_side() -> Layout {
    let mut layout = Layout::Pane { session: SessionKey(1) };
    assert!(layout.split(SessionKey(1), SessionKey(2), Axis::Horizontal, Side::After));
    layout
}

pub(super) struct Pane {
    pub(super) view: WindowView,
    pub(super) glyphs: Glyphs,
}

impl Pane {
    pub(super) fn new(size: (u32, u32), layout: Option<Layout>) -> Self {
        Self::with(&Settings::default(), size, layout)
    }

    pub(super) fn with(settings: &Settings, size: (u32, u32), layout: Option<Layout>) -> Self {
        let keymap = Keymap::new(Platform::Other, &Keybindings::default());
        let style = WindowStyle { platform: Platform::Other, titlebar: TitlebarStyle::Custom };
        let mut view = WindowView::new(style, settings, Theme::ferrum_dark().unwrap(), keymap);
        let glyphs = Glyphs::new(Fonts::new(Family::Embedded, None).unwrap(), 3 << 20);
        let mut out = Vec::new();
        view.handle(&UiEvent::Resized { size, scale_factor: 1.0 }, &mut out);
        let mut model = model();
        model.projects[0].sessions.push(session(3, "tests"));
        view.set_model(Model { layout, ..model });
        view.prepare(&glyphs, &mut out).unwrap();
        view.prepare(&glyphs, &mut out).unwrap(); // claims the sizes
        Self { view, glyphs }
    }

    pub(super) fn event(&mut self, event: &UiEvent<'_>) -> Vec<Action> {
        let mut out = Vec::new();
        self.view.handle(event, &mut out);
        self.view.prepare(&self.glyphs, &mut out).unwrap();
        out
    }

    pub(super) fn command(&mut self, command: Command) -> Vec<Action> {
        self.event(&UiEvent::Key(press(command)))
    }

    pub(super) fn button(&mut self, point: Point, state: ButtonState, at: Instant) -> Vec<Action> {
        let click = Click { button: PointerButton::Left, point, at };
        self.event(&UiEvent::Button(click, state))
    }

    /// The daemon stores a saved layout and the model shows it.
    pub(super) fn echo(&mut self, out: &[Action]) {
        if let Some(layout) = saved(out) {
            let model = Model { layout: Some(layout.clone()), ..self.view.model().clone() };
            self.view.set_model(model);
        }
    }

    pub(super) fn frame(&self, id: u64) -> Frame {
        *self.view.panes.geometry.frame_of(SessionId(id)).unwrap()
    }

    pub(super) fn divider(&self) -> Point {
        let line = self.view.panes.geometry.dividers[0].line;
        Point::new(line.x, line.y + line.height / 2)
    }
}

/// The key press of `command`'s Linux/Windows default chord.
pub(super) fn press(command: Command) -> KeyEvent<'static> {
    let info = command.info().unwrap();
    let chord = ferrum_config::Chord::parse(info.chord).unwrap();
    crate::keymap::press_of(&chord).unwrap()
}

pub(super) fn saved(out: &[Action]) -> Option<&Layout> {
    out.iter().find_map(|action| match action {
        Action::SaveLayout(layout) => Some(layout),
        _ => None,
    })
}

#[test]
fn every_pane_is_attached_and_a_click_or_the_arrows_move_the_focus() {
    let mut pane = Pane::new(sidebar_tests::SIZE, None);
    let mut out = Vec::new();
    pane.view.set_model(Model { layout: Some(side_by_side()), ..pane.view.model().clone() });
    pane.view.prepare(&pane.glyphs, &mut out).unwrap();
    let attached: Vec<_> = out
        .iter()
        .filter_map(|a| match a {
            Action::AttachSession { session, .. } => Some(*session),
            _ => None,
        })
        .collect();
    assert_eq!(attached, [SessionId(2)], "the new pane attaches; the focused one already was");
    let right = pane.frame(2).rect;
    let at = Point::new(right.x + right.width / 2, right.y + right.height / 2);
    let out = pane.button(at, ButtonState::Pressed, Instant::now());
    assert!(out.contains(&Action::FocusSession(SessionId(2))), "a click focuses its pane");
    let _released = pane.button(at, ButtonState::Released, Instant::now());
    assert_eq!(pane.view.model().focused, Some(SessionId(2)));
    let out = pane.command(Command::FocusPane(Direction::Left));
    assert!(out.contains(&Action::FocusSession(SessionId(1))), "Alt+Left (docs/09 §7)");
    assert!(
        pane.command(Command::FocusPane(Direction::Left))
            .iter()
            .all(|a| !matches!(a, Action::FocusSession(_)))
    );
}

#[test]
fn a_split_asks_for_a_session_or_shakes_below_ten_by_three_cells() {
    let mut pane = Pane::new(sidebar_tests::SIZE, Some(side_by_side()));
    let out = pane.command(Command::SplitDown);
    let split = Action::SplitPane { session: SessionId(1), axis: Axis::Vertical };
    assert!(out.contains(&split), "docs/09 §4 Split down: {out:?}");
    // 20 columns of terminal area hold one 10-column pane, not two.
    let mut small = Pane::new((400, 300), None);
    let width = small.frame(1).rect.width;
    let out = small.command(Command::SplitRight);
    assert!(out.iter().all(|a| !matches!(a, Action::SplitPane { .. })), "{width} px: refused");
    assert!(out.iter().any(|a| matches!(a, Action::Animate(_))), "the shake runs");
    assert_eq!(small.view.pane_state.refusal, Some(pane_state::Refusal::Shaking(0)));
    let mut steps = 0;
    while small.view.pane_state.refusal.is_some() {
        let mut out = Vec::new();
        small.view.animate(&mut out);
        steps += 1;
        let wakes = out.iter().filter(|a| matches!(a, Action::Animate(_))).count();
        assert_eq!(wakes, usize::from(small.view.pane_state.refusal.is_some()), "one at a time");
    }
    assert_eq!(steps, usize::from(pane_events::SHAKE_STEPS));
}

#[test]
fn dragging_a_divider_resizes_and_a_double_click_equalizes() {
    let mut pane = Pane::new(sidebar_tests::SIZE, Some(side_by_side()));
    let start = pane.divider();
    let before = pane.frame(1).rect.width;
    let now = Instant::now();
    let out = pane.event(&UiEvent::PointerMoved(start));
    assert!(out.contains(&Action::SetCursor(CursorIcon::Resize(ResizeEdge::East))));
    assert_eq!(pane.view.pane_state.hot_divider, Some(0), "the hovered divider shows the accent");
    let _pressed = pane.button(start, ButtonState::Pressed, now);
    let moved = Point::new(start.x - 200, start.y);
    let out = pane.event(&UiEvent::PointerMoved(moved));
    assert!(out.iter().any(|a| matches!(a, Action::ResizeSession { .. }) || *a == Action::Redraw));
    let width = pane.frame(1).rect.width;
    assert!(width.abs_diff(before - 200) <= 1, "the divider follows the pointer: {width}");
    let out = pane.button(moved, ButtonState::Released, now);
    let layout = saved(&out).expect("the new ratio is stored");
    assert!(layout.ratio(0).unwrap() < 500);
    pane.echo(&out);
    // Far past the edge: the left pane keeps 10 columns (docs/09 §4).
    let _pressed = pane.button(pane.divider(), ButtonState::Pressed, now + Duration::from_secs(2));
    let _moved = pane.event(&UiEvent::PointerMoved(Point::new(0, start.y)));
    let least = pane.view.pane_state.laid_out.unwrap().0.least.0;
    assert_eq!(pane.frame(1).rect.width, least);
    let at = now + Duration::from_secs(3);
    let out = pane.button(pane.divider(), ButtonState::Released, at);
    pane.echo(&out);
    let click = |pane: &mut Pane, ms| {
        let when = at + Duration::from_millis(ms);
        let _pressed = pane.button(pane.divider(), ButtonState::Pressed, when);
        pane.button(pane.divider(), ButtonState::Released, when)
    };
    let _first = click(&mut pane, 100);
    let out = click(&mut pane, 200);
    assert_eq!(saved(&out).and_then(|l| l.ratio(0)), Some(500), "double-click equalizes");
}

#[test]
fn the_keyboard_resizes_by_cells_and_equalizes() {
    let mut pane = Pane::new(sidebar_tests::SIZE, Some(side_by_side()));
    let before = pane.frame(1).rect.width;
    let cell = pane.view.pane_state.laid_out.unwrap().1.metrics.width;
    let held = pane.command(Command::ResizePane(Direction::Right));
    assert_eq!(saved(&held), None, "stored when the key is let go, not on every repeat");
    let mut release = press(Command::ResizePane(Direction::Right));
    release.state = crate::input::KeyState::Released;
    let out = pane.event(&UiEvent::Key(release));
    let ratio = saved(&out).and_then(|l| l.ratio(0)).expect("stored");
    assert!(ratio > 500);
    let mut moved = Model { layout: saved(&out).cloned(), ..pane.view.model().clone() };
    moved.focused = Some(SessionId(1));
    pane.view.set_model(moved);
    let _laid = pane.event(&UiEvent::Modifiers(Modifiers::NONE));
    let grown = pane.frame(1).rect.width - before;
    assert!(grown.abs_diff(cell) <= 1, "one cell (window.pane_resize_cells): {grown} vs {cell}");
    let out = pane.command(Command::EqualizePanes);
    assert_eq!(saved(&out).and_then(|l| l.ratio(0)), Some(500));
}

#[test]
fn zoom_fills_the_area_and_toggles_back() {
    let mut pane = Pane::new(sidebar_tests::SIZE, Some(side_by_side()));
    let area = pane.view.layout.terminal;
    let _zoomed = pane.command(Command::ZoomPane);
    assert_eq!(pane.view.panes.geometry.frames.len(), 1);
    assert_eq!(pane.frame(1).rect, area, "docs/09 §4: fills the area; the sidebar remains");
    assert!(pane.view.layout.sidebar.width > 0);
    let _back = pane.command(Command::ZoomPane);
    assert_eq!(pane.view.panes.geometry.frames.len(), 2);
}

#[test]
fn swapping_moves_the_focused_pane() {
    let mut pane = Pane::new(sidebar_tests::SIZE, Some(side_by_side()));
    let out = pane.command(Command::SwapPane(Direction::Right));
    let sessions = saved(&out).unwrap().sessions();
    assert_eq!(sessions, [SessionKey(2), SessionKey(1)]);
}

#[test]
fn a_session_dragged_onto_a_pane_lands_in_the_zone_under_the_pointer() {
    let mut pane = Pane::new(sidebar_tests::SIZE, Some(side_by_side()));
    let now = Instant::now();
    let item = row_center(&pane.view, SidebarRow::Session(0, 2));
    let _pressed = pane.button(item, ButtonState::Pressed, now);
    let right = pane.frame(2).rect;
    let edge = Point::new(right.right() - 5, right.y + right.height / 2);
    let out = pane.event(&UiEvent::PointerMoved(edge));
    assert!(out.contains(&Action::Redraw), "the drop zone shows");
    let out = pane.button(edge, ButtonState::Released, now);
    let place = Action::PlacePane {
        session: SessionId(3),
        target: SessionId(2),
        placement: Placement::Beside(Direction::Right),
    };
    assert!(out.contains(&place), "{out:?}");
    let center = Point::new(right.x + right.width / 2, right.y + right.height / 2);
    let _pressed = pane.button(item, ButtonState::Pressed, now);
    let _moved = pane.event(&UiEvent::PointerMoved(center));
    let out = pane.button(center, ButtonState::Released, now);
    let swap = Action::PlacePane {
        session: SessionId(3),
        target: SessionId(2),
        placement: Placement::Swap,
    };
    assert!(out.contains(&swap));
}

#[test]
fn q_40_and_every_default_chord_follow_docs_09_section_7() {
    let mac = Keymap::new(Platform::Mac, &Keybindings::default());
    let press = |mods: Modifiers| KeyEvent::press(Key::Named(NamedKey::Down), mods);
    let ctrl_cmd = Modifiers::CTRL.with(Modifiers::SUPER);
    let cmd_opt = Modifiers::SUPER.with(Modifiers::ALT);
    assert_eq!(mac.lookup(&press(ctrl_cmd)), Some(Command::NextProject));
    assert_eq!(mac.lookup(&press(cmd_opt)), Some(Command::FocusPane(Direction::Down)));
    for platform in [Platform::Mac, Platform::Other] {
        let mut seen = std::collections::HashSet::new();
        for info in crate::COMMANDS {
            let chord = if platform == Platform::Mac { info.chord_mac } else { info.chord };
            if let Some(press) =
                ferrum_config::Chord::parse(chord).as_ref().and_then(crate::press_of)
            {
                assert!(seen.insert((press.key, press.modifiers)), "{chord} twice ({})", info.name);
                // docs/09 §7: Ctrl+Shift on Linux/Windows, never Ctrl+Alt (AltGr on Windows).
                let ctrl_alt = Modifiers::CTRL.with(Modifiers::ALT);
                let altgr = platform == Platform::Other && press.modifiers.contains(ctrl_alt);
                let old = ["next_project", "previous_project"]; // docs/09 §7 fixes these two
                assert!(!altgr || old.contains(&info.name), "{chord} is AltGr ({})", info.name);
            }
        }
    }
}
