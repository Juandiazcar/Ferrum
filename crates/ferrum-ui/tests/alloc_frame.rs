//! A frame of the window is on the paint path (`docs/03` §3 rule 8: no per-frame allocation):
//! once the session's grid exists and the glyphs on screen are cached, applying the daemon's
//! damage and painting the window (terminal rows with an image under them, cursor, unchanged
//! chrome) allocates nothing.
//! One test per binary: `dhat` profiles the process (`harness = false`, main thread).

#![allow(
    clippy::unwrap_used,
    clippy::indexing_slicing,
    reason = "test code: a failed expectation is a failed test"
)]

use ferrum_config::{Keybindings, Settings};
use ferrum_proto::{
    Attrs, Bytes, CellRef, CellWidth, Color, Cursor, CursorShape, DaemonMessage, Damage,
    IMAGES_MINOR, ImageHold, ImagePlacement, List, RowBlock, SessionId, Snapshot, Style,
    TerminalModes, Text, Viewport,
};
use ferrum_render::Glyphs;
use ferrum_render::Target;
use ferrum_render::font::{Family, Fonts};
use ferrum_ui::layout::{Platform, TitlebarStyle};
use ferrum_ui::model::Model;
use ferrum_ui::{Keymap, Theme, UiEvent, WindowStyle, WindowView};

#[cfg(not(miri))] // dhat is not supported under Miri
#[global_allocator]
static ALLOC: dhat::Alloc = dhat::Alloc;

/// The reference window (`docs/03` §1).
const SIZE: (u32, u32) = (1440, 900);
/// Frames measured, each with changed rows and a moved cursor.
const FRAMES: u16 = 100;
/// Frames before measuring: every glyph of the rows cached, every buffer at its working size.
const WARM_UP: u16 = 8;
const SESSION: SessionId = SessionId(1);

fn cursor(col: u16, row: u16) -> Cursor {
    Cursor { col, row, shape: CursorShape::Block, is_blinking: false, is_visible: true }
}

/// Damage for frame `index`: two rows of colored text that change with the index.
fn damage(index: u16, cols: u16) -> DaemonMessage {
    let mut rows = RowBlock::new();
    let style = Style { attrs: Attrs::BOLD, fg: Color::indexed(2), ..Style::default() };
    let texts = ["$ cargo build", "   Compiling ferrum-ui v0.1.0", "error[E0308]: mismatched"];
    for y in 0..2_u16 {
        let text = texts[usize::from((index + y) % 3)];
        let cells = text.char_indices().map(|(at, _)| CellRef {
            text: &text[at..=at],
            width: CellWidth::Single,
            style,
        });
        rows.push_row(y * 7, cols, cells).unwrap();
    }
    DaemonMessage::Damage(Damage {
        session_id: SESSION,
        rows,
        cursor: cursor(index % 20, 2),
        scroll_delta: 0,
        modes: None,
        has_more: false,
    })
}

fn blocks() -> u64 {
    dhat::HeapStats::get().total_blocks
}

/// A translucent image of 8 by 8 pixels under the text of the first ten rows.
fn image() -> [DaemonMessage; 3] {
    let placement = ImagePlacement {
        image: 1,
        line: 0,
        col: 0,
        cols: 40,
        rows: 10,
        skip: (0, 0),
        offset: (0, 0),
        size: (400, 200),
        cell: (10, 20),
        source: [0, 0, 8, 8],
        z: -1,
        hold: ImageHold::Line,
    };
    let placements = List::new(vec![placement]).unwrap();
    let bytes = Bytes::new([90; 4 * 8 * 8].as_slice());
    let (session_id, image, size) = (SESSION, 1, (8, 8));
    [
        DaemonMessage::ScreenTop { session_id, numbering: 0, line: 0 },
        DaemonMessage::Images { session_id, numbering: 0, placements },
        DaemonMessage::ImageData { session_id, image, size, original: size, offset: 0, bytes },
    ]
}

fn frames_allocate_nothing() {
    let _profiler = dhat::Profiler::builder().testing().build();
    let settings = Settings::default();
    let keymap = Keymap::new(Platform::Other, &Keybindings::default());
    let style = WindowStyle { platform: Platform::Other, titlebar: TitlebarStyle::Custom };
    let mut view = WindowView::new(style, &settings, Theme::ferrum_dark().unwrap(), keymap);
    let mut glyphs = Glyphs::new(Fonts::new(Family::Embedded, None).unwrap(), 3 << 20);
    let mut actions = Vec::new();
    view.handle(&UiEvent::Resized { size: SIZE, scale_factor: 1.0 }, &mut actions);
    view.set_protocol_minor(IMAGES_MINOR);
    view.set_model(Model { focused: Some(SESSION), ..Model::default() });
    view.prepare(&glyphs, &mut actions).unwrap();
    let viewport: Viewport = view.terminal().unwrap().grid_size().unwrap();
    let snapshot = DaemonMessage::Snapshot(Snapshot {
        session_id: SESSION,
        viewport,
        cursor: cursor(0, 0),
        modes: TerminalModes::default(),
        title: Text::new(""),
        rows: RowBlock::new(),
        has_more: false,
        history_rows: 0,
    });
    let [top, places, pixels] = image();
    view.apply(&top, &mut actions).unwrap();
    view.apply(&places, &mut actions).unwrap();
    view.apply(&snapshot, &mut actions).unwrap();
    assert!(view.apply(&pixels, &mut actions).unwrap(), "the image is complete: a frame");
    let messages: Vec<DaemonMessage> =
        (0..WARM_UP + FRAMES).map(|i| damage(i, viewport.cols)).collect();
    let mut pixels = vec![0; (SIZE.0 * SIZE.1) as usize];
    let mut target = Target::new(&mut pixels, SIZE.0, SIZE.1).unwrap();
    view.paint(&mut glyphs, &mut target, 0);
    view.prepare(&glyphs, &mut actions).unwrap(); // claims the size
    actions.clear();
    let mut before = 0;
    for (index, message) in messages.iter().enumerate() {
        if index == usize::from(WARM_UP) {
            before = blocks();
        }
        view.apply(message, &mut actions).unwrap();
        view.prepare(&glyphs, &mut actions).unwrap();
        view.paint(&mut glyphs, &mut target, 1);
    }
    let allocated = blocks() - before;
    assert!(actions.is_empty(), "no session resize in steady state");
    assert_eq!(allocated, 0, "{allocated} allocations in {FRAMES} steady-state frames");
}

fn main() {
    ferrum_testkit::single_test::single_test("frames_allocate_nothing", frames_allocate_nothing);
}
