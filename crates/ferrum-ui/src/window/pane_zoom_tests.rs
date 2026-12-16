//! Zoom in the window (`docs/09` §1, §4, `docs/03` §3 rule 2): a zoom ends when the keyboard goes
//! to another pane, and the panes it hides are detached until they show again.

use std::time::Instant;

use ferrum_config::{Keybindings, Settings};
use ferrum_project::{Axis, Layout, SessionKey, Side};
use ferrum_proto::{
    Cursor, CursorShape, DaemonMessage, RowBlock, SessionId, Snapshot, TerminalModes, Text,
};
use ferrum_render::Glyphs;
use ferrum_render::font::{Family, Fonts};

use super::sidebar_tests::{SIZE, model, row_center};
use super::*;
use crate::input::{Key, KeyEvent, NamedKey};
use crate::widgets::sidebar::SidebarRow;
use crate::widgets::{Click, PointerButton};
use crate::{Command, Keymap, Theme};

/// A window showing 1 | 2, the first focused.
fn window() -> (WindowView, Glyphs) {
    let keymap = Keymap::new(Platform::Other, &Keybindings::default());
    let style = WindowStyle { platform: Platform::Other, titlebar: TitlebarStyle::Custom };
    let mut view =
        WindowView::new(style, &Settings::default(), Theme::ferrum_dark().unwrap(), keymap);
    let glyphs = Glyphs::new(Fonts::new(Family::Embedded, None).unwrap(), 3 << 20);
    let mut out = Vec::new();
    view.handle(&UiEvent::Resized { size: SIZE, scale_factor: 1.0 }, &mut out);
    let mut layout = Layout::Pane { session: SessionKey(1) };
    assert!(layout.split(SessionKey(1), SessionKey(2), Axis::Horizontal, Side::After));
    view.set_model(Model { layout: Some(layout), ..model() });
    view.prepare(&glyphs, &mut out).unwrap();
    (view, glyphs)
}

fn handle(view: &mut WindowView, glyphs: &Glyphs, event: &UiEvent<'_>) -> Vec<Action> {
    let mut out = Vec::new();
    view.handle(event, &mut out);
    view.prepare(glyphs, &mut out).unwrap();
    out
}

fn zoom() -> UiEvent<'static> {
    let press = KeyEvent::press(Key::Char('z'), Modifiers::CTRL.with(Modifiers::SHIFT));
    UiEvent::Key(press)
}

fn attached(out: &[Action]) -> Vec<u64> {
    out.iter()
        .filter_map(|a| match a {
            Action::AttachSession { session, .. } => Some(session.0),
            _ => None,
        })
        .collect()
}

fn click(point: Point, state: ButtonState) -> UiEvent<'static> {
    UiEvent::Button(Click { button: PointerButton::Left, point, at: Instant::now() }, state)
}

#[test]
fn a_zoom_ends_when_the_keyboard_goes_to_another_pane() {
    // Ctrl+Tab, Go to session 2 and a sidebar click all reach the app, which focuses session 2.
    let tab = KeyEvent::press(Key::Named(NamedKey::Tab), Modifiers::CTRL);
    let go_to = KeyEvent::press(Key::Char('2'), Modifiers::ALT);
    let paths = [
        ("Ctrl+Tab", Action::Command(Command::NextSession)),
        ("Go to session 2", Action::Command(Command::GoToSession(2))),
        ("sidebar click", Action::FocusSession(SessionId(2))),
    ];
    for (index, (path, asked)) in paths.into_iter().enumerate() {
        let (mut view, glyphs) = window();
        let _zoomed = handle(&mut view, &glyphs, &zoom());
        assert_eq!(view.panes.zoomed(), Some(SessionId(1)));
        let out = match index {
            0 => handle(&mut view, &glyphs, &UiEvent::Key(tab)),
            1 => handle(&mut view, &glyphs, &UiEvent::Key(go_to)),
            _ => {
                let row = row_center(&view, SidebarRow::Session(0, 1));
                let _pressed = handle(&mut view, &glyphs, &click(row, ButtonState::Pressed));
                handle(&mut view, &glyphs, &click(row, ButtonState::Released))
            }
        };
        assert!(out.contains(&asked), "{path}: {out:?}");
        let model = Model { focused: Some(SessionId(2)), ..view.model().clone() };
        view.set_model(model);
        let out = handle(&mut view, &glyphs, &UiEvent::Modifiers(Modifiers::NONE));
        assert_eq!(view.panes.zoomed(), None, "{path}: the zoom ends");
        assert_eq!(view.panes.geometry.frames.len(), 2, "{path}");
        assert_eq!(attached(&out), [2], "{path}: the hidden pane comes back");
    }
}

fn snapshot(session: u64, viewport: ferrum_proto::Viewport) -> DaemonMessage {
    let cursor =
        Cursor { col: 0, row: 0, shape: CursorShape::Block, is_blinking: false, is_visible: true };
    DaemonMessage::Snapshot(Snapshot {
        session_id: SessionId(session),
        viewport,
        cursor,
        modes: TerminalModes::default(),
        title: Text::new(""),
        rows: RowBlock::new(),
        has_more: false,
        history_rows: 0,
    })
}

#[test]
fn panes_a_zoom_hides_are_detached_and_drop_their_rows() {
    let (mut view, glyphs) = window();
    let viewport = view.pane_view(SessionId(2)).unwrap().grid_size().unwrap();
    view.apply(&snapshot(2, viewport), &mut Vec::new()).unwrap();
    let out = handle(&mut view, &glyphs, &zoom());
    assert!(out.contains(&Action::DetachSession(SessionId(2))), "{out:?}");
    assert_eq!(view.pane_view(SessionId(2)).unwrap().session(), None, "its rows go");
    let out = handle(&mut view, &glyphs, &zoom());
    assert_eq!(attached(&out), [2], "attached again when shown");
}
