//! Window logic without a window (`docs/08` §2, UI logic): synthetic events in, actions out, and
//! a paint into an in-memory buffer with the embedded font.

use std::time::{Duration, Instant};

use ferrum_config::{Keybindings, Settings};
use ferrum_proto::{
    CellRef, CellWidth, Cursor, CursorShape, DaemonMessage, Modes, ProjectId, RowBlock, SessionId,
    Snapshot, Style, TerminalModes, Text, Uuid, Viewport,
};
use ferrum_render::font::{Family, Fonts};
use ferrum_render::{Glyphs, Rgb, Target};

use super::*;
use crate::input::{Key, KeyEvent, NamedKey};
use crate::layout;
use crate::model::{
    ProjectEntry, SessionChips, SessionDetails, SessionEntry, SessionState, StatusLine,
};
use crate::widgets::{Click, PointerButton};
use crate::{Command, CursorIcon, Keymap, Theme};

const SIZE: (u32, u32) = (1440, 900);

fn glyphs() -> Glyphs {
    Glyphs::new(Fonts::new(Family::Embedded, None).unwrap(), 3 << 20)
}

fn window(platform: Platform) -> (WindowView, Glyphs) {
    let settings = Settings::default();
    let keymap = Keymap::new(platform, &Keybindings::default());
    let style = WindowStyle { platform, titlebar: TitlebarStyle::Custom };
    let mut view = WindowView::new(style, &settings, Theme::ferrum_dark().unwrap(), keymap);
    let mut out = Vec::new();
    view.handle(&UiEvent::Resized { size: SIZE, scale_factor: 1.0 }, &mut out);
    let glyphs = glyphs();
    view.set_model(model());
    view.prepare(&glyphs, &mut out).unwrap();
    (view, glyphs)
}

fn model() -> Model {
    let sessions = vec![
        SessionEntry {
            id: SessionId(1),
            name: "backend".into(),
            state: SessionState::Running,
            details: SessionDetails::default(),
            chips: SessionChips::default(),
        },
        SessionEntry {
            id: SessionId(2),
            name: "logs".into(),
            state: SessionState::Activity,
            details: SessionDetails::default(),
            chips: SessionChips::default(),
        },
    ];
    let id = ProjectId(Uuid::from_u128(9));
    Model {
        projects: vec![ProjectEntry {
            id,
            name: "Helpdesk".into(),
            color: Rgb::new(232, 89, 12),
            icon: None,
            roots: vec!["/work/helpdesk".into()],
            sessions,
        }],
        shown: Some(id),
        focused: Some(SessionId(1)),
        layout: None,
        status: StatusLine {
            project: "Helpdesk".into(),
            branch: Some("main".into()),
            cwd: Some("~/work".into()),
            session_count: 2,
            memory_bytes: Some(38_000_000),
        },
        is_connected: true,
        refused: None,
    }
}

fn snapshot(session: SessionId, viewport: Viewport, modes: Modes) -> DaemonMessage {
    let mut rows = RowBlock::new();
    let cell = CellRef { text: "$", width: CellWidth::Single, style: Style::default() };
    rows.push_row(0, viewport.cols, [cell]).unwrap();
    DaemonMessage::Snapshot(Snapshot {
        session_id: session,
        viewport,
        cursor: Cursor {
            col: 2,
            row: 0,
            shape: CursorShape::Block,
            is_blinking: false,
            is_visible: true,
        },
        modes: TerminalModes { modes, kitty_keyboard: 0 },
        title: Text::new(""),
        rows,
        has_more: false,
        history_rows: 0,
    })
}

fn click(x: u32, y: u32, at: Instant) -> Click {
    Click { button: PointerButton::Left, point: Point::new(x, y), at }
}

fn attach(view: &mut WindowView, glyphs: &Glyphs, modes: Modes) -> Viewport {
    let viewport = view.terminal().unwrap().grid_size().unwrap();
    view.apply(&snapshot(SessionId(1), viewport, modes), &mut Vec::new()).unwrap();
    let mut out = Vec::new();
    view.prepare(glyphs, &mut out).unwrap();
    assert!(out.is_empty(), "the snapshot has the pane's size");
    viewport
}

#[test]
fn the_reference_window_holds_a_200_column_grid() {
    let (view, _) = window(Platform::Other);
    let viewport = view.terminal().unwrap().grid_size().unwrap();
    // 1192 px wide terminal area minus 2 x 8 px padding, 13 px JetBrains Mono cells of 8 px.
    assert!((140..=150).contains(&viewport.cols), "{viewport:?}");
    assert!(viewport.rows >= 45, "{viewport:?}");
}

#[test]
fn titlebar_controls_and_drag_region() {
    let (mut view, _) = window(Platform::Other);
    let now = Instant::now();
    let mut out = Vec::new();
    let close = click(SIZE.0 - 10, 18, now);
    view.handle(&UiEvent::Button(close, ButtonState::Pressed), &mut out);
    view.handle(&UiEvent::Button(close, ButtonState::Released), &mut out);
    assert!(out.contains(&Action::CloseWindow));
    out.clear();
    let drag = click(400, 18, now);
    view.handle(&UiEvent::Button(drag, ButtonState::Pressed), &mut out);
    view.handle(&UiEvent::Button(drag, ButtonState::Released), &mut out);
    let again = click(400, 18, now + Duration::from_millis(100));
    view.handle(&UiEvent::Button(again, ButtonState::Pressed), &mut out);
    assert_eq!(out.iter().filter(|a| **a == Action::DragWindow).count(), 1);
    assert!(out.contains(&Action::ToggleMaximize));
}

#[test]
fn edges_resize_and_change_the_cursor() {
    let (mut view, _) = window(Platform::Other);
    let mut out = Vec::new();
    view.handle(&UiEvent::PointerMoved(Point::new(0, 450)), &mut out);
    assert_eq!(out, [Action::SetCursor(CursorIcon::Resize(layout::ResizeEdge::West))]);
    out.clear();
    view.handle(&UiEvent::Button(click(1439, 899, Instant::now()), ButtonState::Pressed), &mut out);
    assert_eq!(out, [Action::ResizeWindow(layout::ResizeEdge::SouthEast)]);
    out.clear();
    view.handle(&UiEvent::State(WindowState::Maximized), &mut out);
    view.handle(&UiEvent::PointerMoved(Point::new(0, 450)), &mut out);
    assert!(!out.iter().any(|a| matches!(a, Action::SetCursor(CursorIcon::Resize(_)))));
}

#[test]
fn sidebar_items_focus_sessions() {
    let (mut view, _) = window(Platform::Other);
    let mut out = Vec::new();
    // Rows of 28 px from y = 37 (inside the 1 px border): header, project, backend, logs.
    let logs = click(60, 37 + 3 * 28 + 5, Instant::now());
    view.handle(&UiEvent::Button(logs, ButtonState::Pressed), &mut out);
    assert_eq!(out, [Action::Redraw], "pressed: painted, not yet acted");
    out.clear();
    view.handle(&UiEvent::Button(logs, ButtonState::Released), &mut out);
    assert_eq!(out, [Action::FocusSession(SessionId(2)), Action::Redraw]);
}

#[test]
fn the_sidebar_edge_resizes_it_within_bounds() {
    let (mut view, _) = window(Platform::Other);
    let mut out = Vec::new();
    let edge = view.layout().sidebar.right();
    view.handle(&UiEvent::PointerMoved(Point::new(edge, 400)), &mut out);
    assert_eq!(out, [Action::SetCursor(CursorIcon::Resize(layout::ResizeEdge::East))]);
    out.clear();
    view.handle(&UiEvent::Button(click(edge, 400, Instant::now()), ButtonState::Pressed), &mut out);
    view.handle(&UiEvent::PointerMoved(Point::new(1_000, 400)), &mut out);
    assert_eq!(view.layout().sidebar.width, 420, "docs/09 §1: at most 420 px");
    view.handle(&UiEvent::PointerMoved(Point::new(301, 400)), &mut out);
    assert_eq!(view.layout().sidebar.width, 300);
    out.clear();
    view.handle(&UiEvent::Button(click(301, 400, Instant::now()), ButtonState::Released), &mut out);
    assert_eq!(out, [Action::SidebarResized(300)], "remembered in window.toml");
    view.set_sidebar_width(10);
    assert_eq!(view.layout().sidebar.width, 160, "docs/09 §1: at least 160 px");
}

#[test]
fn the_window_menu_and_controls_are_reachable_by_keyboard() {
    let (mut view, _) = window(Platform::Other);
    let mut out = Vec::new();
    view.handle(&UiEvent::Key(KeyEvent::press(Key::Char(' '), Modifiers::ALT)), &mut out);
    let origin = Point::new(view.layout().titlebar.x, view.layout().titlebar.bottom());
    assert_eq!(out, [Action::WindowMenu(origin), Action::Redraw]);
}

#[test]
fn keys_go_to_the_keymap_then_the_terminal() {
    let (mut view, glyphs) = window(Platform::Other);
    attach(&mut view, &glyphs, Modes::default());
    let mut out = Vec::new();
    view.handle(&UiEvent::Key(KeyEvent::typed("l", Modifiers::NONE)), &mut out);
    assert_eq!(out, [Action::Input { session: SessionId(1), bytes: b"l".to_vec() }]);
    out.clear();
    let new_session = KeyEvent::press(Key::Char('t'), Modifiers::CTRL.with(Modifiers::SHIFT));
    view.handle(&UiEvent::Key(new_session), &mut out);
    assert_eq!(out, [Action::Command(Command::NewSession), Action::Redraw]);
    out.clear();
    let pass =
        KeyEvent::press(Key::Named(NamedKey::Escape), Modifiers::CTRL.with(Modifiers::SHIFT));
    view.handle(&UiEvent::Key(pass), &mut out);
    view.handle(&UiEvent::Key(new_session), &mut out);
    assert!(out.iter().any(|a| matches!(a, Action::Input { .. })), "pass-through sends the key");
}

#[test]
fn the_wheel_scrolls_history_or_reports_to_the_program() {
    let (mut view, glyphs) = window(Platform::Other);
    attach(&mut view, &glyphs, Modes::default());
    let mut out = Vec::new();
    view.handle(&UiEvent::PointerMoved(Point::new(700, 400)), &mut out);
    out.clear();
    view.handle(&UiEvent::Wheel(WheelDelta::Lines(1.0)), &mut out);
    assert!(out.contains(&Action::Scroll { session: SessionId(1), offset: 3 }));
    out.clear();
    view.handle(&UiEvent::Key(KeyEvent::typed("x", Modifiers::NONE)), &mut out);
    assert_eq!(
        out[0],
        Action::Scroll { session: SessionId(1), offset: 0 },
        "typing returns to the live screen"
    );

    let (mut view, glyphs) = window(Platform::Other);
    attach(&mut view, &glyphs, Modes(Modes::MOUSE_NORMAL.0 | Modes::MOUSE_SGR.0));
    let mut out = Vec::new();
    view.handle(&UiEvent::PointerMoved(Point::new(700, 400)), &mut out);
    view.handle(&UiEvent::Wheel(WheelDelta::Lines(-1.0)), &mut out);
    let reports = out
        .iter()
        .filter(|a| matches!(a, Action::Input { bytes, .. } if bytes.starts_with(b"\x1b[<65;")))
        .count();
    assert_eq!(reports, 3);
}

#[test]
fn ime_preedit_and_commit_reach_the_terminal() {
    let (mut view, glyphs) = window(Platform::Other);
    attach(&mut view, &glyphs, Modes::default());
    let mut out = Vec::new();
    view.handle(&UiEvent::Preedit("にほ"), &mut out);
    assert_eq!(out, [Action::Redraw]);
    out.clear();
    view.handle(&UiEvent::Commit("日本"), &mut out);
    assert_eq!(out[0], Action::Input { session: SessionId(1), bytes: "日本".as_bytes().to_vec() });
    assert!(view.ime_area().is_some());
}

#[test]
fn painting_repaints_only_what_changed() {
    let (mut view, mut glyphs) = window(Platform::Other);
    attach(&mut view, &glyphs, Modes::default());
    let mut pixels = vec![0; (SIZE.0 * SIZE.1) as usize];
    let mut target = Target::new(&mut pixels, SIZE.0, SIZE.1).unwrap();
    let first = view.paint(&mut glyphs, &mut target, 0).len();
    assert!(first >= 8, "titlebar, sidebar, status bar, the pane and the window border");
    assert!(view.paint(&mut glyphs, &mut target, 1).is_empty(), "nothing changed");
    let mut model = view.model().clone();
    model.status.memory_bytes = Some(40_000_000);
    assert!(view.set_model(model));
    let damage = view.paint(&mut glyphs, &mut target, 1).to_vec();
    assert_eq!(damage, [view.layout().status]);
    let theme = Theme::ferrum_dark().unwrap();
    let background = theme.chrome.chrome_bg;
    assert_eq!(pixels[(500 * SIZE.0 + 100) as usize], background.pixel(), "the sidebar background");
    let border = theme.chrome.border.pixel();
    for (x, y) in [(0, 0), (700, 0), (0, 450), (SIZE.0 - 1, 450), (700, SIZE.1 - 1)] {
        assert_eq!(
            pixels[(y * SIZE.0 + x) as usize],
            border,
            "docs/09 §1.1: 1 px border at {x},{y}"
        );
    }
}

#[test]
fn the_rail_and_a_disconnected_daemon_paint() {
    let (mut view, mut glyphs) = window(Platform::Mac);
    let mut out = Vec::new();
    view.handle(&UiEvent::Key(KeyEvent::press(Key::Char('b'), Modifiers::SUPER)), &mut out);
    assert_eq!(view.layout().sidebar.width, 48);
    out.clear();
    let mut model = view.model().clone();
    model.is_connected = false;
    view.set_model(model.clone());
    let mut pixels = vec![0; (SIZE.0 * SIZE.1) as usize];
    let mut target = Target::new(&mut pixels, SIZE.0, SIZE.1).unwrap();
    assert_ne!(view.paint(&mut glyphs, &mut target, 0), []);
    model.refused = Some("2.0".into());
    view.set_model(model);
    let status = view.layout().status;
    let click_at = click(status.x + 10, status.y + 5, Instant::now());
    view.handle(&UiEvent::Button(click_at, ButtonState::Pressed), &mut out);
    assert_eq!(out, [Action::Command(Command::RestartDaemon)], "docs/02 §4: the restart offer");
    assert_ne!(view.paint(&mut glyphs, &mut target, 1), [], "the refusal is painted");
}

/// A window whose keymap binds `focus_chrome` to Ctrl+Shift+F6 (`docs/09` §7 gives it no
/// default chord).
fn window_with_focus_chord() -> (WindowView, Glyphs, KeyEvent<'static>) {
    let mut user = Keybindings::default();
    let name = ferrum_config::ActionName::try_from("focus_chrome".to_owned()).unwrap();
    let chord = ferrum_config::Chord::parse("Ctrl+Shift+F6");
    user.bindings = vec![ferrum_config::Binding::new(name, chord)];
    let style = WindowStyle { platform: Platform::Other, titlebar: TitlebarStyle::Custom };
    let keymap = Keymap::new(Platform::Other, &user);
    let mut view =
        WindowView::new(style, &Settings::default(), Theme::ferrum_dark().unwrap(), keymap);
    let (mut out, glyphs) = (Vec::new(), glyphs());
    view.handle(&UiEvent::Resized { size: SIZE, scale_factor: 1.0 }, &mut out);
    view.set_model(model());
    view.prepare(&glyphs, &mut out).unwrap();
    let ctrl_shift = Modifiers::CTRL.with(Modifiers::SHIFT);
    (view, glyphs, KeyEvent::press(Key::Named(NamedKey::F(6)), ctrl_shift))
}

#[test]
fn the_keyboard_walks_the_chrome_in_tab_order_with_a_focus_ring() {
    use crate::widgets::sidebar::SidebarRow;
    use crate::widgets::titlebar::TitleHit;
    let (mut view, mut glyphs, chord) = window_with_focus_chord();
    attach(&mut view, &glyphs, Modes::default());
    let mut out = Vec::new();
    let mut press = |view: &mut WindowView, key: KeyEvent<'_>| {
        out.clear();
        view.handle(&UiEvent::Key(key), &mut out);
        out.clone()
    };
    let tab = KeyEvent::press(Key::Named(NamedKey::Tab), Modifiers::NONE);
    let back = KeyEvent::press(Key::Named(NamedKey::Tab), Modifiers::SHIFT);
    let enter = KeyEvent::press(Key::Named(NamedKey::Enter), Modifiers::NONE);
    assert_eq!(press(&mut view, chord), [Action::Redraw]);
    assert_eq!(view.chrome_focus(), Some(FocusStop::Title(TitleHit::Search)));
    assert_eq!(press(&mut view, enter), [Action::Command(Command::CommandPalette), Action::Redraw]);
    let order = [
        FocusStop::Title(TitleHit::Minimize),
        FocusStop::Title(TitleHit::Maximize),
        FocusStop::Title(TitleHit::Close),
        FocusStop::Row(SidebarRow::Project(0)),
        FocusStop::Row(SidebarRow::Session(0, 0)),
        FocusStop::Row(SidebarRow::Session(0, 1)),
        FocusStop::Row(SidebarRow::NewProject),
        FocusStop::Title(TitleHit::Search),
    ];
    for stop in order {
        press(&mut view, tab);
        assert_eq!(view.chrome_focus(), Some(stop), "docs/09 §10: a logical Tab order");
    }
    press(&mut view, back);
    assert_eq!(view.chrome_focus(), Some(FocusStop::Row(SidebarRow::NewProject)));
    assert_eq!(press(&mut view, enter), [Action::Command(Command::NewProject), Action::Redraw]);
    press(&mut view, back);
    let space = KeyEvent::typed(" ", Modifiers::NONE);
    assert_eq!(press(&mut view, space), [Action::FocusSession(SessionId(2)), Action::Redraw]);
    assert!(press(&mut view, KeyEvent::typed("x", Modifiers::NONE)).is_empty(), "not typed");

    // The ring: the accent along the focused row's left edge (row 4 of the sidebar).
    press(&mut view, tab);
    let mut pixels = vec![0; (SIZE.0 * SIZE.1) as usize];
    let mut target = Target::new(&mut pixels, SIZE.0, SIZE.1).unwrap();
    view.paint(&mut glyphs, &mut target, 0);
    let sidebar = view.layout().sidebar;
    let row = sidebar.y + 4 * 28 + 10;
    let accent = Theme::ferrum_dark().unwrap().chrome.accent.pixel();
    assert_eq!(pixels[(row * SIZE.0 + sidebar.x) as usize], accent, "the focus ring");

    press(&mut view, KeyEvent::press(Key::Named(NamedKey::Escape), Modifiers::NONE));
    assert_eq!(view.chrome_focus(), None, "Esc gives the keyboard back to the terminal");
    let typed = press(&mut view, KeyEvent::typed("x", Modifiers::NONE));
    assert!(typed.iter().any(|a| matches!(a, Action::Input { .. })));
    press(&mut view, chord);
    view.handle(&UiEvent::Button(click(700, 400, Instant::now()), ButtonState::Pressed), &mut out);
    assert_eq!(view.chrome_focus(), None, "a click hides the ring");
}

#[test]
fn the_negotiated_protocol_reaches_the_terminal_pane() {
    let (mut view, glyphs) = window(Platform::Other);
    attach(&mut view, &glyphs, Modes::default());
    view.set_protocol_minor(ferrum_proto::HISTORY_WINDOW_MINOR - 1);
    let mut out = Vec::new();
    view.handle(&UiEvent::PointerMoved(Point::new(700, 400)), &mut out);
    out.clear();
    view.handle(&UiEvent::Wheel(WheelDelta::Lines(1.0)), &mut out);
    assert!(!out.iter().any(|a| matches!(a, Action::Scroll { .. })), "a 1.1 daemon: live screen");
}
