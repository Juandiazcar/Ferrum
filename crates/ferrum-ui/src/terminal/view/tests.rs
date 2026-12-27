//! The terminal view without a window: input, wheel, IME and focus become the actions the app
//! sends to the daemon; painting fills the pane.

use ferrum_proto::{
    CellRef, CellWidth, Cursor as ProtoCursor, CursorShape as ProtoShape, Modes, RowBlock,
    Snapshot, Style, TerminalModes, Text,
};
use ferrum_render::font::{Family, FontSpec, Fonts};
use ferrum_render::{Glyphs, Target};

use super::*;
use crate::Theme;
use crate::input::{KeyEvent, Modifiers, ScrollDirection};
use crate::terminal::colors::BoldIsBright;
use ferrum_proto::HISTORY_WINDOW_MINOR;

/// A buffer of this age, with nothing over the text.
fn held(age: u8) -> Held {
    Held { age, covered: Rect::default() }
}

const SESSION: SessionId = SessionId(3);
/// The stable number of the top row of [`view`].
pub(super) const TOP: u64 = 100;

pub(super) fn view(modes: Modes) -> (TerminalView, Glyphs) {
    let resolver = Resolver::new(Theme::ferrum_dark().unwrap().terminal, BoldIsBright::Off);
    let mut view = TerminalView::new(resolver, KittyKeyboard::Enabled);
    let fonts = Fonts::new(Family::Embedded, None).unwrap();
    let spec =
        FontSpec { size_px: 13.0, scale_factor: 1.0, line_height: 1.0, letter_spacing_px: 0.0 };
    let metrics = fonts.cell_metrics(&spec).unwrap();
    assert_eq!(
        view.set_layout(Rect::new(0, 0, 800, 600), metrics, (8, 6)),
        None,
        "nothing attached"
    );
    let viewport = view.grid_size().unwrap();
    let mut rows = RowBlock::new();
    let cell = CellRef { text: "$", width: CellWidth::Single, style: Style::default() };
    rows.push_row(0, viewport.cols, [cell]).unwrap();
    let snapshot = Snapshot {
        session_id: SESSION,
        viewport,
        cursor: ProtoCursor {
            col: 2,
            row: 0,
            shape: ProtoShape::Bar,
            is_blinking: false,
            is_visible: true,
        },
        modes: TerminalModes { modes, kitty_keyboard: 0 },
        title: Text::new(""),
        rows,
        has_more: false,
        history_rows: 0,
    };
    let top = DaemonMessage::ScreenTop { session_id: SESSION, numbering: 0, line: TOP };
    assert_eq!(view.apply(&top).unwrap(), Update::None);
    assert_eq!(view.apply(&DaemonMessage::Snapshot(snapshot)).unwrap(), Update::Redraw);
    (view, Glyphs::new(fonts, 3 << 20))
}

fn input(bytes: &[u8]) -> Action {
    Action::Input { session: SESSION, bytes: bytes.to_vec() }
}

#[test]
fn keys_become_input_and_return_to_the_live_screen() {
    let (mut view, _) = view(Modes::default());
    let mut out = Vec::new();
    view.key(&KeyEvent::typed("a", Modifiers::NONE), &mut out);
    assert_eq!(out, [input(b"a")]);
    out.clear();
    view.wheel(2, Point::new(100, 100), Modifiers::NONE, &mut out);
    assert_eq!(out, [Action::Scroll { session: SESSION, offset: 2 }]);
    out.clear();
    view.key(&KeyEvent::typed("b", Modifiers::NONE), &mut out);
    assert_eq!(out, [Action::Scroll { session: SESSION, offset: 0 }, input(b"b")]);
}

#[test]
fn a_new_pane_size_asks_for_a_session_resize() {
    let (mut view, glyphs) = view(Modes::default());
    let spec =
        FontSpec { size_px: 13.0, scale_factor: 1.0, line_height: 1.0, letter_spacing_px: 0.0 };
    let metrics = glyphs.fonts().cell_metrics(&spec).unwrap();
    let size = view.grid_size().unwrap();
    assert_eq!(view.set_layout(Rect::new(0, 0, 800, 600), metrics, (8, 6)), None);
    let resize = view.set_layout(Rect::new(0, 0, 400, 600), metrics, (8, 6));
    let Some(Action::ResizeSession { viewport, .. }) = resize else { panic!("a resize") };
    assert!(viewport.cols < size.cols && viewport.rows == size.rows);
    // Back before the daemon's answer, whose size would else stay.
    let back = view.set_layout(Rect::new(0, 0, 800, 600), metrics, (8, 6));
    assert_eq!(back, Some(Action::ResizeSession { session: SESSION, viewport: size }));
}

#[test]
fn mouse_wheel_and_focus_follow_the_modes() {
    let tracked = Modes(Modes::MOUSE_BUTTON.0 | Modes::MOUSE_SGR.0 | Modes::FOCUS_REPORTING.0);
    let (mut view, _) = view(tracked);
    let mut out = Vec::new();
    view.mouse(MouseAction::Press(MouseButton::Left), Point::new(9, 7), Modifiers::NONE, &mut out);
    view.mouse(MouseAction::Motion(None), Point::new(30, 7), Modifiers::NONE, &mut out);
    view.mouse(
        MouseAction::Release(MouseButton::Left),
        Point::new(30, 7),
        Modifiers::NONE,
        &mut out,
    );
    view.wheel(-1, Point::new(30, 7), Modifiers::NONE, &mut out);
    let sent: Vec<&[u8]> = out
        .iter()
        .filter_map(
            |a| if let Action::Input { bytes, .. } = a { Some(bytes.as_slice()) } else { None },
        )
        .collect();
    assert_eq!(sent[0], b"\x1b[<0;1;1M");
    assert!(sent[1].starts_with(b"\x1b[<32;"), "a drag with the button held");
    assert!(sent[2].ends_with(b"m"), "the release");
    assert!(sent[3].starts_with(b"\x1b[<65;"), "the wheel is reported");
    assert_eq!(view.set_focus(WindowFocus::Unfocused), Some(input(b"\x1b[O")));

    let alternate = Modes(Modes::ALT_SCREEN.0 | Modes::ALTERNATE_SCROLL.0);
    let (mut view, _) = self::view(alternate);
    let mut out = Vec::new();
    view.wheel(1, Point::new(30, 7), Modifiers::NONE, &mut out);
    assert_eq!(out, [input(b"\x1b[A")]);
}

#[test]
fn the_ime_composition_paints_and_commits() {
    let (mut view, mut glyphs) = view(Modes::default());
    let mut pixels = vec![0; 800 * 600];
    let mut target = Target::new(&mut pixels, 800, 600).unwrap();
    assert!(!view.paint(&mut glyphs, &mut target, held(0)).is_empty(), "the first frame paints");
    assert_eq!(view.paint(&mut glyphs, &mut target, held(1)), [], "nothing changed");
    view.set_preedit("日本");
    assert_eq!(view.paint(&mut glyphs, &mut target, held(1)).len(), 1, "the cursor row repaints");
    assert_eq!(view.commit("日本"), Some(input("日本".as_bytes())));
    assert_eq!(view.paint(&mut glyphs, &mut target, held(1)).len(), 1, "the composition is gone");
    assert!(view.ime_area().is_some());
}

#[test]
fn a_blinking_cursor_blinks_only_while_focused() {
    let (mut view, _) = view(Modes::default());
    assert!(!view.cursor_blinks(), "a steady cursor");
    let viewport = view.grid_size().unwrap();
    let mut rows = RowBlock::new();
    rows.push_row(0, viewport.cols, []).unwrap();
    let cursor = ProtoCursor {
        col: 0,
        row: 0,
        shape: ProtoShape::Block,
        is_blinking: true,
        is_visible: true,
    };
    let snapshot = Snapshot {
        session_id: SESSION,
        viewport,
        cursor,
        modes: TerminalModes::default(),
        title: Text::new(""),
        rows,
        has_more: false,
        history_rows: 0,
    };
    view.apply(&DaemonMessage::Snapshot(snapshot)).unwrap();
    assert!(view.cursor_blinks());
    let cache = view.cache.as_ref().unwrap();
    assert!(view.cursor(cache).is_some());
    assert!(view.blink());
    assert!(view.cursor(view.cache.as_ref().unwrap()).is_none(), "the hidden half");
    assert_eq!(view.set_focus(WindowFocus::Unfocused), None, "no focus reports asked");
    assert!(!view.cursor_blinks(), "NFR-PERF-06: no blink timer while unfocused");
    assert!(view.cursor(view.cache.as_ref().unwrap()).is_some(), "a hollow cursor, shown");
    assert!(view.blink(), "back to shown once");
    assert!(!view.blink(), "then nothing to do");
}

#[test]
fn a_split_first_snapshot_waits_for_its_rows() {
    let resolver = Resolver::new(Theme::ferrum_dark().unwrap().terminal, BoldIsBright::Off);
    let mut view = TerminalView::new(resolver, KittyKeyboard::Enabled);
    let viewport = Viewport { cols: 4, rows: 2 };
    let cursor = ProtoCursor {
        col: 0,
        row: 0,
        shape: ProtoShape::Block,
        is_blinking: false,
        is_visible: true,
    };
    let snapshot = Snapshot {
        session_id: SESSION,
        viewport,
        cursor,
        modes: TerminalModes::default(),
        title: Text::new(""),
        rows: RowBlock::new(),
        has_more: true,
        history_rows: 0,
    };
    assert_eq!(view.apply(&DaemonMessage::Snapshot(snapshot)).unwrap(), Update::None);
    let mut rows = RowBlock::new();
    rows.push_row(1, 4, []).unwrap();
    let last =
        DaemonMessage::Rows { session_id: SESSION, region: ferrum_proto::RowRegion::Screen, rows };
    assert_eq!(view.apply(&last).unwrap(), Update::Redraw);
}

#[test]
fn the_screen_text_is_readable() {
    let (view, _) = view(Modes::default());
    let mut text = String::new();
    view.screen_text(&mut text);
    assert!(text.starts_with("$\n"), "{text:?}");
}

#[test]
fn a_daemon_before_protocol_1_2_keeps_the_live_screen() {
    // A 1.1 daemon answers `Scroll` with `Rows(History)`, which never ends the history.
    let (mut view, _) = view(Modes::default());
    view.set_protocol_minor(HISTORY_WINDOW_MINOR - 1);
    let mut out = Vec::new();
    view.wheel(3, Point::new(100, 100), Modifiers::NONE, &mut out);
    view.page(ScrollDirection::Up, &mut out);
    assert!(out.is_empty(), "no scroll into rows past the history");
    let history = DaemonMessage::Rows {
        session_id: SESSION,
        region: ferrum_proto::RowRegion::History,
        rows: RowBlock::new(),
    };
    assert_eq!(view.apply(&history).unwrap(), Update::Redraw);
    assert_eq!(view.cache.as_ref().unwrap().offset(), 0);
    view.set_protocol_minor(HISTORY_WINDOW_MINOR);
    view.page(ScrollDirection::Up, &mut out);
    assert!(matches!(out[..], [Action::Scroll { offset, .. }] if offset > 0), "1.2 scrolls");
}

/// `FR-TERM-016`, `docs/09` §5: the OSC 8 link and the URL under the pointer, underlined while
/// Ctrl/Cmd is held.
#[test]
fn the_link_under_the_pointer_is_found_and_underlined_with_the_key_held() {
    use crate::terminal::{Link, LinkModifier};
    let (mut view, _) = view(Modes::default());
    let cols = view.grid_size().unwrap().cols;
    let mut rows = RowBlock::new();
    let linked = Style { link: Some("https://osc8.test/"), ..Style::default() };
    let cell = |text, style| CellRef { text, width: CellWidth::Single, style };
    rows.push_row(1, cols, [cell("o", linked), cell("k", linked)]).unwrap();
    let url = "see https://x.test/a";
    let found: Vec<_> = url.char_indices().map(|(at, _)| &url[at..=at]).collect();
    rows.push_row(2, cols, found.iter().map(|t| cell(t, Style::default()))).unwrap();
    let message =
        DaemonMessage::Rows { session_id: SESSION, region: ferrum_proto::RowRegion::Screen, rows };
    view.apply(&message).unwrap();
    let cursor = view.ime_area().unwrap(); // column 2 of row 0
    let at = |col: u32, row: u32| {
        let x = cursor.x - 2 * cursor.width + col * cursor.width + 1;
        Point::new(x, cursor.y + row * cursor.height + 1)
    };
    assert!(view.hover(at(1, 1)));
    assert_eq!(view.hovered_target(), Some("https://osc8.test/"));
    assert!(!view.hover(at(1, 1)), "the same cell");
    assert!(view.hover(at(8, 2)));
    assert_eq!(view.hovered_link(), Some(&Link::Url("https://x.test/a".into())));
    assert_eq!(view.underlined(), None, "not underlined without the key");
    assert!(view.set_link_modifier(LinkModifier::Held));
    assert_eq!(view.underlined(), Some(((2, 4), (2, 19))));
    assert_eq!(view.link_under(at(0, 2)), None, "`see` is no link");
    // B-4: output elsewhere keeps the hovered link, its target and its underline.
    let damage = |rows: RowBlock| {
        DaemonMessage::Damage(ferrum_proto::Damage {
            session_id: SESSION,
            rows,
            cursor: ProtoCursor {
                col: 2,
                row: 0,
                shape: ProtoShape::Bar,
                is_blinking: false,
                is_visible: true,
            },
            scroll_delta: 0,
            modes: None,
            has_more: false,
        })
    };
    let mut clock = RowBlock::new();
    clock.push_row(0, cols, [cell("1", Style::default())]).unwrap();
    view.apply(&damage(clock)).unwrap();
    assert_eq!(view.hovered_target(), Some("https://x.test/a"), "still shown");
    assert_eq!(view.underlined(), Some(((2, 4), (2, 19))), "still underlined");
    let mut gone = RowBlock::new();
    gone.push_row(2, cols, [cell("x", Style::default())]).unwrap();
    assert_eq!(view.apply(&damage(gone)).unwrap(), Update::Redraw);
    assert_eq!((view.hovered_target(), view.underlined()), (None, None), "its text changed");
}
