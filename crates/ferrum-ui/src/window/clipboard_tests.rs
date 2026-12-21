//! Selection, copy and paste, OSC 52, links and drops in the window, without a window
//! (`FR-TERM-014`, `FR-UI-009`, `FR-UI-010`, `FR-TERM-016`, `AC-SEC-01`): events in, actions out.

use std::path::PathBuf;
use std::time::{Duration, Instant};

use ferrum_config::{Keybindings, Osc52Policy, Settings};
use ferrum_proto::{
    CellRef, CellWidth, ClipboardRequest, ClipboardTarget, Cursor, CursorShape, DaemonMessage,
    Modes, Point as Cell, RowBlock, SelectAction, SelectionKind, SelectionShape, SelectionSpan,
    SessionId, Snapshot, Style, TerminalModes, Text,
};
use ferrum_render::Glyphs;
use ferrum_render::font::{Family, Fonts};

use super::sidebar_tests::{SIZE, model};
use super::*;
use crate::input::{Key, KeyEvent, Modifiers};
use crate::terminal::Link;
use crate::widgets::{Click, PointerButton};
use crate::{Command, Keymap, Theme};

const SESSION: SessionId = SessionId(1);
const FIRST_ROW: &str = "see https://example.test/x now";
const LINK_ROW: &str = "osc8";
const OSC8: &str = "https://osc8.test/";

struct Term {
    view: WindowView,
    glyphs: Glyphs,
    /// The top-left of the grid and a cell's size.
    origin: (u32, u32),
    cell: (u32, u32),
}

impl Term {
    fn new(settings: &Settings, modes: Modes, extras: ClipboardExtras) -> Self {
        let keymap = Keymap::new(Platform::Other, &Keybindings::default());
        let style = WindowStyle { platform: Platform::Other, titlebar: TitlebarStyle::Custom };
        let mut view = WindowView::new(style, settings, Theme::ferrum_dark().unwrap(), keymap);
        view.set_clipboard_extras(extras);
        let glyphs = Glyphs::new(Fonts::new(Family::Embedded, None).unwrap(), 3 << 20);
        let mut out = Vec::new();
        view.handle(&UiEvent::Resized { size: SIZE, scale_factor: 1.0 }, &mut out);
        view.set_model(model());
        view.prepare(&glyphs, &mut out).unwrap();
        let viewport = view.terminal().unwrap().grid_size().unwrap();
        view.apply(&snapshot(viewport, modes), &mut out).unwrap();
        let cursor = view.ime_area().unwrap(); // the cursor is at column 2, row 0
        let origin = (cursor.x - 2 * cursor.width, cursor.y);
        Self { view, glyphs, origin, cell: (cursor.width, cursor.height) }
    }

    fn at(&self, col: u32, row: u32) -> Point {
        Point::new(self.origin.0 + col * self.cell.0 + 1, self.origin.1 + row * self.cell.1 + 1)
    }

    fn event(&mut self, event: &UiEvent<'_>) -> Vec<Action> {
        let mut out = Vec::new();
        self.view.handle(event, &mut out);
        self.view.prepare(&self.glyphs, &mut out).unwrap();
        out
    }

    fn press(&mut self, button: PointerButton, point: Point, at: Instant) -> Vec<Action> {
        let _moved = self.event(&UiEvent::PointerMoved(point));
        self.event(&UiEvent::Button(Click { button, point, at }, ButtonState::Pressed))
    }

    fn release(&mut self, button: PointerButton, point: Point) -> Vec<Action> {
        let click = Click { button, point, at: Instant::now() };
        self.event(&UiEvent::Button(click, ButtonState::Released))
    }

    fn select_daemon(&mut self, span: Option<SelectionSpan>) {
        let message = DaemonMessage::Selection { session_id: SESSION, span };
        self.view.apply(&message, &mut Vec::new()).unwrap();
    }

    fn key(&mut self, text: &'static str, modifiers: Modifiers) -> Vec<Action> {
        self.event(&UiEvent::Key(KeyEvent::typed(text, modifiers)))
    }
}

fn snapshot(viewport: ferrum_proto::Viewport, modes: Modes) -> DaemonMessage {
    let mut rows = RowBlock::new();
    let plain = |text| CellRef { text, width: CellWidth::Single, style: Style::default() };
    let first: Vec<String> = FIRST_ROW.chars().map(String::from).collect();
    rows.push_row(0, viewport.cols, first.iter().map(|t| plain(t.as_str()))).unwrap();
    let linked = Style { link: Some(OSC8), ..Style::default() };
    let second: Vec<String> = LINK_ROW.chars().map(String::from).collect();
    let cells = second.iter().map(|t| CellRef { style: linked, ..plain(t.as_str()) });
    rows.push_row(1, viewport.cols, cells).unwrap();
    DaemonMessage::Snapshot(Snapshot {
        session_id: SESSION,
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

fn term() -> Term {
    Term::new(&Settings::default(), Modes::default(), ClipboardExtras::None)
}

fn selects(out: &[Action]) -> Vec<SelectAction> {
    out.iter()
        .filter_map(|action| match action {
            Action::Select { session: SESSION, action } => Some(*action),
            _ => None,
        })
        .collect()
}

const fn cell(line: i32, col: u16) -> Cell {
    Cell { line, col }
}

/// `FR-TERM-014`: drag, double-click (word), triple-click (line), Alt+drag (rectangle),
/// Shift+click (extend); a plain click clears.
#[test]
fn the_mouse_selects_by_cells_words_lines_and_rectangles() {
    let mut term = term();
    let now = Instant::now();
    let out = term.press(PointerButton::Left, term.at(1, 0), now);
    let start = SelectAction::Start { point: cell(0, 1), kind: SelectionKind::Simple };
    assert_eq!(selects(&out), [start]);
    let out = term.event(&UiEvent::PointerMoved(term.at(5, 1)));
    assert_eq!(selects(&out), [SelectAction::Extend(cell(1, 5))]);
    let out = term.release(PointerButton::Left, term.at(5, 1));
    assert_eq!(selects(&out), []);
    // A second and a third quick click on the same cell: word, then line.
    let _first = term.press(PointerButton::Left, term.at(5, 0), now);
    let _up = term.release(PointerButton::Left, term.at(5, 0));
    let out = term.press(PointerButton::Left, term.at(5, 0), now + Duration::from_millis(50));
    assert_eq!(
        selects(&out),
        [SelectAction::Start { point: cell(0, 5), kind: SelectionKind::Word }]
    );
    let _up = term.release(PointerButton::Left, term.at(5, 0));
    let out = term.press(PointerButton::Left, term.at(5, 0), now + Duration::from_millis(100));
    assert_eq!(
        selects(&out),
        [SelectAction::Start { point: cell(0, 5), kind: SelectionKind::Line }]
    );
    let out = term.release(PointerButton::Left, term.at(5, 0));
    assert_eq!(selects(&out), [], "a triple-click is a selection, not a clear");
    // Alt: a rectangle; a click that does not move clears it.
    let _alt = term.event(&UiEvent::Modifiers(Modifiers::ALT));
    let later = now + Duration::from_secs(5);
    let out = term.press(PointerButton::Left, term.at(2, 1), later);
    assert_eq!(
        selects(&out),
        [SelectAction::Start { point: cell(1, 2), kind: SelectionKind::Block }]
    );
    let out = term.release(PointerButton::Left, term.at(2, 1));
    assert_eq!(selects(&out), [SelectAction::Clear]);
    // Shift+click extends the selection the daemon shows.
    let _none = term.event(&UiEvent::Modifiers(Modifiers::SHIFT));
    term.select_daemon(Some(span((0, 1), (0, 3))));
    let out = term.press(PointerButton::Left, term.at(7, 1), later + Duration::from_secs(5));
    assert_eq!(selects(&out), [SelectAction::Extend(cell(1, 7))]);
}

fn span(start: (i32, u16), end: (i32, u16)) -> SelectionSpan {
    SelectionSpan {
        start: cell(start.0, start.1),
        end: cell(end.0, end.1),
        shape: SelectionShape::Linear,
    }
}

#[test]
fn a_program_tracking_the_mouse_gets_the_clicks_unless_shift_is_held() {
    let mut term = Term::new(&Settings::default(), Modes::MOUSE_NORMAL, ClipboardExtras::None);
    let out = term.press(PointerButton::Left, term.at(1, 0), Instant::now());
    assert_eq!(selects(&out), []);
    assert!(out.iter().any(|a| matches!(a, Action::Input { .. })), "reported: {out:?}");
    let out = term.release(PointerButton::Left, term.at(1, 0));
    assert!(out.iter().any(|a| matches!(a, Action::Input { .. })), "release reported");
    let _shift = term.event(&UiEvent::Modifiers(Modifiers::SHIFT));
    let out = term.press(PointerButton::Left, term.at(1, 0), Instant::now());
    assert_eq!(selects(&out).len(), 1, "Shift selects");
    assert!(!out.iter().any(|a| matches!(a, Action::Input { .. })));
}

/// `FR-TERM-014` auto-scroll: a drag past the bottom asks for one wake-up at a time, each step
/// scrolls a line and extends; none once the drag ends.
#[test]
fn dragging_past_an_edge_auto_scrolls_only_while_the_drag_lasts() {
    let mut term = term();
    let _press = term.press(PointerButton::Left, term.at(1, 1), Instant::now());
    let _scrolled_up = term.event(&UiEvent::Wheel(WheelDelta::Lines(1.0)));
    let below = Point::new(term.at(3, 0).x, SIZE.1 - 30);
    let pace = Duration::from_millis(50);
    let out = term.event(&UiEvent::PointerMoved(below));
    assert_eq!(out.iter().filter(|a| **a == Action::AutoScroll(pace)).count(), 1);
    let again = term.event(&UiEvent::PointerMoved(Point::new(below.x + 1, below.y)));
    assert!(!again.contains(&Action::AutoScroll(pace)), "one wake-up at a time");
    let mut out = Vec::new();
    term.view.auto_scroll(&mut out);
    assert!(out.contains(&Action::AutoScroll(pace)), "still past the edge: {out:?}");
    assert!(out.iter().any(|a| matches!(a, Action::Scroll { .. })));
    assert!(matches!(selects(&out).last(), Some(SelectAction::Extend(_))));
    let _up = term.release(PointerButton::Left, below);
    let mut out = Vec::new();
    term.view.auto_scroll(&mut out);
    assert_eq!(out, [], "no step after the drag");
}

#[test]
fn copy_paste_and_the_selection_from_the_daemon() {
    let mut term = term();
    assert_eq!(term.event(&UiEvent::Key(pane_tests::press(Command::Copy))), [Action::Redraw]);
    term.select_daemon(Some(span((0, 4), (0, 8))));
    assert!(term.view.terminal().unwrap().has_selection());
    let out = term.event(&UiEvent::Key(pane_tests::press(Command::Copy)));
    let copy = Action::CopySelection { session: SESSION, board: ClipboardTarget::Clipboard };
    assert!(out.contains(&copy));
    let out = term.event(&UiEvent::Key(pane_tests::press(Command::Paste)));
    assert!(out.contains(&Action::Paste { session: SESSION, board: ClipboardTarget::Clipboard }));
    term.select_daemon(None);
    assert!(!term.view.terminal().unwrap().has_selection());
}

fn inputs(out: &[Action]) -> Vec<Vec<u8>> {
    out.iter()
        .filter_map(|action| match action {
            Action::Input { bytes, .. } => Some(bytes.clone()),
            _ => None,
        })
        .collect()
}

/// `AC-SEC-01` (`docs/10` §3 item 2) and `docs/09` §5, §12 through the window.
#[test]
fn pastes_follow_the_policy() {
    let mut term = term();
    let mut out = Vec::new();
    term.view.paste(SESSION, "ls -la", &mut out);
    assert_eq!(inputs(&out), [b"ls -la".to_vec()]);
    out.clear();
    term.view.paste(SESSION, "one\ntwo", &mut out);
    assert_eq!(inputs(&out), Vec::<Vec<u8>>::new(), "asks first");
    let enter =
        UiEvent::Key(KeyEvent::press(Key::Named(crate::input::NamedKey::Enter), Modifiers::NONE));
    assert_eq!(inputs(&term.event(&enter)), [b"one\rtwo".to_vec()]);
    out.clear();
    // B-3, `docs/09` §12: over 1 MB asks with the size, up to the limit (3 MB by default).
    let large = "x".repeat(3_000_000);
    term.view.paste(SESSION, &large, &mut out);
    assert_eq!(inputs(&out), Vec::<Vec<u8>>::new(), "asks first");
    assert_eq!(inputs(&term.event(&enter)), [large.into_bytes()]);
    out.clear();
    term.view.paste(SESSION, &"x".repeat(3_000_001), &mut out);
    assert_eq!(inputs(&out), Vec::<Vec<u8>>::new(), "refused");
    let notice = "Paste not sent: 3.0 MB is over the 3 MB limit (Settings, Terminal, paste limit).";
    assert_eq!(term.view.notice.as_deref(), Some(notice), "the size and the limit");
    let mut settings = Settings::default();
    settings.terminal.paste_limit_mb = ferrum_config::PasteLimitMb::new(1).unwrap();
    let mut small = term_with(&settings);
    small.view.paste(SESSION, &"x".repeat(1_000_001), &mut out);
    assert_eq!(inputs(&out), Vec::<Vec<u8>>::new());
    assert!(small.view.notice.as_deref().is_some_and(|n| n.contains("over the 1 MB limit")));
    let mut bracketed =
        Term::new(&Settings::default(), Modes::BRACKETED_PASTE, ClipboardExtras::None);
    out.clear();
    bracketed.view.paste(SESSION, "a\x1b[201~b\nc", &mut out);
    assert_eq!(inputs(&out), [b"\x1b[200~ab\nc\x1b[201~".to_vec()], "no question, sanitized");
}

#[test]
fn smart_copy_copies_with_a_selection_and_pastes_off_the_alternate_screen() {
    let mut settings = Settings::default();
    settings.terminal.smart_copy = true;
    let mut term = Term::new(&settings, Modes::default(), ClipboardExtras::None);
    let out = term.key("c", Modifiers::CTRL);
    assert_eq!(inputs(&out), [vec![3]], "no selection: SIGINT's byte");
    term.select_daemon(Some(span((0, 0), (0, 2))));
    let out = term.key("c", Modifiers::CTRL);
    assert!(
        out.contains(&Action::CopySelection {
            session: SESSION,
            board: ClipboardTarget::Clipboard
        })
    );
    assert_eq!(selects(&out), [SelectAction::Clear]);
    let out = term.key("v", Modifiers::CTRL);
    assert!(out.contains(&Action::Paste { session: SESSION, board: ClipboardTarget::Clipboard }));
    let mut tui = Term::new(&settings, Modes::ALT_SCREEN, ClipboardExtras::None);
    assert_eq!(inputs(&tui.key("v", Modifiers::CTRL)), [vec![0x16]], "a TUI gets Ctrl+V");
    let mut off = term_with(&Settings::default());
    assert_eq!(inputs(&off.key("v", Modifiers::CTRL)), [vec![0x16]], "off: always the program's");
}

fn term_with(settings: &Settings) -> Term {
    Term::new(settings, Modes::default(), ClipboardExtras::None)
}

/// `docs/11` §5: the primary selection on Linux, the right-click on Windows, neither on macOS.
#[test]
fn the_platform_clipboard_buttons() {
    let mut linux = Term::new(&Settings::default(), Modes::default(), ClipboardExtras::Primary);
    let now = Instant::now();
    let _press = linux.press(PointerButton::Left, linux.at(1, 0), now);
    let _drag = linux.event(&UiEvent::PointerMoved(linux.at(4, 0)));
    let out = linux.release(PointerButton::Left, linux.at(4, 0));
    assert!(
        out.contains(&Action::CopySelection { session: SESSION, board: ClipboardTarget::Primary })
    );
    let out = linux.press(PointerButton::Middle, linux.at(1, 0), now);
    assert!(out.contains(&Action::Paste { session: SESSION, board: ClipboardTarget::Primary }));
    let mut windows =
        Term::new(&Settings::default(), Modes::default(), ClipboardExtras::RightClick);
    let out = windows.press(PointerButton::Right, windows.at(1, 0), now);
    assert!(out.contains(&Action::Paste { session: SESSION, board: ClipboardTarget::Clipboard }));
    windows.select_daemon(Some(span((0, 0), (0, 2))));
    let out = windows.press(PointerButton::Right, windows.at(1, 0), now);
    let copy = Action::CopySelection { session: SESSION, board: ClipboardTarget::Clipboard };
    let clear = Action::Select { session: SESSION, action: SelectAction::Clear };
    let at_copy = out.iter().position(|a| *a == copy);
    assert!(at_copy.is_some() && at_copy < out.iter().position(|a| *a == clear), "{out:?}");
    let mut mac = term();
    let out = mac.press(PointerButton::Middle, mac.at(1, 0), now);
    assert!(!out.iter().any(|a| matches!(a, Action::Paste { .. })));
    let mut copy_on_select = Settings::default();
    copy_on_select.terminal.copy_on_select = true;
    let mut term = term_with(&copy_on_select);
    let _press = term.press(PointerButton::Left, term.at(1, 0), now);
    let _drag = term.event(&UiEvent::PointerMoved(term.at(4, 0)));
    let out = term.release(PointerButton::Left, term.at(4, 0));
    assert!(
        out.contains(&Action::CopySelection {
            session: SESSION,
            board: ClipboardTarget::Clipboard
        })
    );
}

/// `AC-SEC-01` (`docs/10` §3 item 4): writes allowed with a notice unless denied; reads only
/// under `ask`, once the user allows.
#[test]
fn osc_52_follows_the_policy() {
    let store =
        ClipboardRequest::Store { target: ClipboardTarget::Clipboard, text: Text::new("x") };
    let load = ClipboardRequest::Load { target: ClipboardTarget::Clipboard };
    let mut term = term();
    let mut out = Vec::new();
    term.view.clipboard_request(SESSION, &store, &mut out);
    let write = Action::WriteClipboard { board: ClipboardTarget::Clipboard, text: "x".into() };
    assert!(out.contains(&write));
    assert_eq!(term.view.notice.as_deref(), Some("backend set the clipboard."));
    out.clear();
    term.view.clipboard_request(SESSION, &load, &mut out);
    assert!(term.view.layers.overlay.is_none(), "write-only: reads are denied");
    let mut deny = Settings::default();
    deny.terminal.osc52 = Osc52Policy::Deny;
    let mut denied = term_with(&deny);
    out.clear();
    denied.view.clipboard_request(SESSION, &store, &mut out);
    assert!(!out.iter().any(|a| matches!(a, Action::WriteClipboard { .. })));
    let mut ask = Settings::default();
    ask.terminal.osc52 = Osc52Policy::Ask;
    let mut asking = term_with(&ask);
    asking.view.clipboard_request(SESSION, &load, &mut out);
    assert!(asking.view.layers.overlay.is_some(), "asks");
    let enter =
        UiEvent::Key(KeyEvent::press(Key::Named(crate::input::NamedKey::Enter), Modifiers::NONE));
    let out = asking.event(&enter);
    let answer =
        Action::AnswerClipboardRead { session: SESSION, board: ClipboardTarget::Clipboard };
    assert!(out.contains(&answer));
}

/// `FR-TERM-016`, `docs/09` §5, `docs/10` §3 item 6: hovering shows the target in the status
/// bar; Ctrl+click opens a found URL or an OSC 8 link; a plain click selects.
#[test]
fn links_show_on_hover_and_open_on_ctrl_click() {
    let mut term = term();
    let _hover = term.event(&UiEvent::PointerMoved(term.at(8, 0)));
    let message = clipboard::status_message(&term.view.panes, term.view.pointer, None);
    assert_eq!(message, Some("https://example.test/x"));
    let _ctrl = term.event(&UiEvent::Modifiers(Modifiers::CTRL));
    let out = term.press(PointerButton::Left, term.at(8, 0), Instant::now());
    let link = Link::Url("https://example.test/x".into());
    assert!(out.contains(&Action::OpenLink { session: SESSION, link }));
    assert_eq!(selects(&out), [], "a link click does not select");
    let _up = term.release(PointerButton::Left, term.at(8, 0));
    let out = term.press(PointerButton::Left, term.at(1, 1), Instant::now());
    assert!(out.contains(&Action::OpenLink { session: SESSION, link: Link::Url(OSC8.into()) }));
    let _up = term.release(PointerButton::Left, term.at(1, 1));
    let _none = term.event(&UiEvent::Modifiers(Modifiers::NONE));
    let out = term.press(PointerButton::Left, term.at(8, 0), Instant::now());
    assert_eq!(selects(&out).len(), 1);
}

#[test]
fn files_dropped_on_a_pane_are_pasted_into_it() {
    let mut term = term();
    let mut out = Vec::new();
    let paths = [PathBuf::from("/a b")];
    term.view.drop_paths(&paths, Some(term.at(3, 3)), &mut out);
    assert_eq!(out, [Action::DropOnPane { session: SESSION, paths: paths.to_vec() }]);
}
