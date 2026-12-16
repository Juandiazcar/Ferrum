//! Splits in the window without a window (`AC-UI-01`: split and zoom, `FR-UI-004`, `docs/09`
//! §4): events in, actions out.

use ferrum_config::{Keybindings, Settings};
use ferrum_project::{Axis, Layout, SessionKey, Side};
use ferrum_proto::SessionId;
use ferrum_render::Glyphs;
use ferrum_render::font::{Family, Fonts};

use super::sidebar_tests::{model, session};
use super::*;
use crate::input::KeyEvent;
use crate::layout::panes::Frame;
use crate::{Command, Keymap, Theme};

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

    pub(super) fn frame(&self, id: u64) -> Frame {
        *self.view.panes.geometry.frame_of(SessionId(id)).unwrap()
    }
}

/// The key press of `command`'s Linux/Windows default chord.
pub(super) fn press(command: Command) -> KeyEvent<'static> {
    let info = command.info().unwrap();
    let chord = ferrum_config::Chord::parse(info.chord).unwrap();
    crate::keymap::press_of(&chord).unwrap()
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
