//! Selection, copy and paste, OSC 52, links and drops in the window, without a window
//! (`FR-TERM-014`, `FR-UI-009`, `FR-UI-010`, `FR-TERM-016`, `AC-SEC-01`): events in, actions out.

use std::path::PathBuf;
use std::time::{Duration, Instant};

use ferrum_config::{Keybindings, Osc52Policy, Settings};
use ferrum_proto::{
    CellRef, CellWidth, ClipboardRequest, ClipboardTarget, Cursor, CursorShape, DaemonMessage,
    Modes, Point as Cell, RowBlock, SelectAction, SelectionKind, SelectionShape, SelectionSpan,
    SessionId, Snapshot, StablePoint, Style, TerminalModes, Text,
};
use ferrum_render::Glyphs;
use ferrum_render::font::{Family, Fonts};

use super::sidebar_tests::{SIZE, model};
use super::*;
use crate::input::{Key, KeyEvent, KeyState, Modifiers};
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
        let top = DaemonMessage::ScreenTop { session_id: SESSION, numbering: 0, line: 0 };
        view.apply(&top, &mut out).unwrap();
        view.apply(&snapshot(viewport, modes), &mut out).unwrap();
        view.prepare(&glyphs, &mut out).unwrap(); // claims the size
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

    /// The confirmation open, `time` later with no key.
    fn wait(&mut self, time: Duration) {
        let Some(Overlay::Confirm(dialog)) = &mut self.view.layers.overlay else {
            panic!("no confirmation is open");
        };
        dialog.age(time);
    }

    fn key(&mut self, text: &'static str, modifiers: Modifiers) -> Vec<Action> {
        self.event(&UiEvent::Key(KeyEvent::typed(text, modifiers)))
    }
}

/// `docs/09` §12: another daemon may give the number of the session to another one.
#[test]
fn a_question_about_a_session_ends_with_the_connection() {
    let mut term = term();
    term.view.paste(SESSION, "one\ntwo", &mut Vec::new());
    assert!(matches!(term.view.layers.overlay, Some(Overlay::Confirm(_))));
    term.view.disconnected();
    assert!(term.view.layers.overlay.is_none());
    term.view.paste(SESSION, "one\ntwo", &mut Vec::new());
    term.view.ask_to_close(None);
    term.view.disconnected();
    let is_question = |overlay: &mut Overlay| matches!(overlay, Overlay::Confirm(_));
    assert!(!term.view.overlays().any(is_question), "also under another one");
    term.view.close_overlay();
    term.view.open_palette();
    term.view.disconnected();
    assert!(term.view.layers.overlay.is_some(), "the palette asks about none");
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

fn named(key: crate::input::NamedKey) -> UiEvent<'static> {
    UiEvent::Key(KeyEvent::press(Key::Named(key), Modifiers::NONE))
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

/// The top row of the terminal is line 0 of its numbering.
const fn stable(line: u64, col: u16) -> StablePoint {
    StablePoint { numbering: 0, line, col }
}

const fn cell(line: i32, col: u16) -> Cell {
    Cell { line, col }
}

fn span(start: (i32, u16), end: (i32, u16)) -> SelectionSpan {
    SelectionSpan {
        start: cell(start.0, start.1),
        end: cell(end.0, end.1),
        shape: SelectionShape::Linear,
    }
}

fn inputs(out: &[Action]) -> Vec<Vec<u8>> {
    out.iter()
        .filter_map(|action| match action {
            Action::Input { bytes, .. } => Some(bytes.clone()),
            _ => None,
        })
        .collect()
}

fn term_with(settings: &Settings) -> Term {
    Term::new(settings, Modes::default(), ClipboardExtras::None)
}

mod copy;
mod inputs;
mod link_pick;
mod links;
mod osc52;
mod paste;
mod selection;
