//! The sidebar's paint path allocates nothing (`docs/03` §3 rule 8): with the glyphs on screen
//! cached, frames where the hovered row changes (a session, a header with its `…`), frames of a
//! drag with its drop line, and whole frames with the menu, the quick switch or the new-project
//! dialog open (the pointer moving over their controls), with the tooltip shown and with a
//! rename in progress paint without one allocation. Sessions show their chips. One test per
//! binary: `dhat` profiles the process (`harness = false`, main thread).

#![allow(
    clippy::unwrap_used,
    clippy::indexing_slicing,
    reason = "test code: a failed expectation is a failed test"
)]

use std::time::Instant;

use ferrum_config::{Keybindings, Settings};
use ferrum_proto::{ProjectId, SessionId, Uuid};
use ferrum_render::font::{Family, Fonts};
use ferrum_render::{Glyphs, Rgb, Target};
use ferrum_ui::input::{Key, KeyEvent, Modifiers, NamedKey};
use ferrum_ui::layout::{Platform, TitlebarStyle};
use ferrum_ui::model::{
    Model, ProjectEntry, SessionChips, SessionDetails, SessionEntry, SessionState,
};
use ferrum_ui::widgets::{Click, PointerButton};
use ferrum_ui::{Action, ButtonState, Keymap, Point, Theme, UiEvent, WindowStyle, WindowView};

#[cfg(not(miri))] // dhat is not supported under Miri
#[global_allocator]
static ALLOC: dhat::Alloc = dhat::Alloc;

/// The reference window (`docs/03` §1).
const SIZE: (u32, u32) = (1440, 900);
/// Frames measured.
const FRAMES: u32 = 100;
/// Frames before measuring: every glyph and tile cached, every buffer at its working size.
const WARM_UP: u32 = 8;
/// Sidebar rows (28 px, below the 36 px titlebar): the project's header, the first session,
/// the third one.
const HEADER: u32 = 36 + 28 + 14;
const ROW_A: u32 = 36 + 2 * 28 + 14;
const ROW_B: u32 = 36 + 4 * 28 + 14;
/// The right end of a header, where its `…` shows.
const MORE_X: u32 = 230;

fn model() -> Model {
    let sessions = (1..=4)
        .map(|id| SessionEntry {
            id: SessionId(id),
            name: format!("session {id}"),
            state: SessionState::Running,
            details: SessionDetails::default(),
            chips: SessionChips {
                branch: Some("feature".into()),
                hint: Some("cargo test".into()),
                exit_code: Some(-2),
                is_busy: true,
                progress: Some(42),
            },
        })
        .collect();
    let project = ProjectEntry {
        id: ProjectId(Uuid::from_u128(1)),
        name: "Helpdesk".into(),
        color: Rgb::new(232, 89, 12),
        icon: None,
        roots: vec!["/w".into()],
        sessions,
    };
    Model {
        projects: vec![project],
        shown: Some(ProjectId(Uuid::from_u128(1))),
        focused: Some(SessionId(1)),
        is_connected: true,
        ..Model::default()
    }
}

fn blocks() -> u64 {
    dhat::HeapStats::get().total_blocks
}

/// Paints `frames` frames, the pointer alternating between two rows; returns the allocations
/// after the warm-up.
fn frames(view: &mut WindowView, glyphs: &mut Glyphs, target: &mut Target<'_>) -> u64 {
    let mut actions = Vec::with_capacity(16);
    let mut before = 0;
    for frame in 0..WARM_UP + FRAMES {
        if frame == WARM_UP {
            before = blocks();
        }
        let point = match frame % 3 {
            0 => Point::new(40, ROW_A),
            1 => Point::new(40, ROW_B),
            _ => Point::new(MORE_X, HEADER),
        };
        view.handle(&UiEvent::PointerMoved(point), &mut actions);
        actions.clear();
        let _damage = view.paint(glyphs, target, 1);
    }
    blocks() - before
}

/// Paints whole frames (nothing reused), the pointer alternating between `points` when there
/// are two; returns the allocations after the warm-up.
fn whole_frames(
    view: &mut WindowView,
    (glyphs, target): (&mut Glyphs, &mut Target<'_>),
    points: &[Point],
) -> u64 {
    let mut actions = Vec::with_capacity(16);
    let mut before = 0;
    for frame in 0..WARM_UP + FRAMES {
        if frame == WARM_UP {
            before = blocks();
        }
        if let Some(point) = points.get(usize::try_from(frame).unwrap() % points.len().max(1)) {
            view.handle(&UiEvent::PointerMoved(*point), &mut actions);
        }
        actions.clear();
        let _damage = view.paint(glyphs, target, 0);
    }
    blocks() - before
}

fn key(view: &mut WindowView, key: Key, modifiers: Modifiers) -> Vec<Action> {
    let mut actions = Vec::new();
    view.handle(&UiEvent::Key(KeyEvent::press(key, modifiers)), &mut actions);
    actions
}

/// `Esc` closes the overlay that was measured (it was open: the terminal got no key).
fn close(view: &mut WindowView) {
    assert_eq!(key(view, Key::Named(NamedKey::Escape), Modifiers::NONE), [Action::Redraw]);
}

/// The menu, the quick switch and the new-project dialog open, the tooltip shown, a rename.
fn layers_allocate_nothing(view: &mut WindowView, glyphs: &mut Glyphs, target: &mut Target<'_>) {
    let mut actions = Vec::new();
    let right =
        Click { button: PointerButton::Right, point: Point::new(40, HEADER), at: Instant::now() };
    view.handle(&UiEvent::Button(right, ButtonState::Pressed), &mut actions);
    let items = [Point::new(60, HEADER + 20), Point::new(60, HEADER + 50)];
    let menu = whole_frames(view, (glyphs, target), &items);
    assert_eq!(menu, 0, "{menu} allocations in {FRAMES} frames with the menu open");
    close(view);
    let _opened = key(view, Key::Char('p'), Modifiers::CTRL);
    let rows = [Point::new(720, 150), Point::new(720, 190)];
    let switch = whole_frames(view, (glyphs, target), &rows);
    assert_eq!(switch, 0, "{switch} allocations in {FRAMES} frames with the quick switch open");
    close(view);
    let _opened = key(view, Key::Char('n'), Modifiers::CTRL.with(Modifiers::SHIFT));
    let controls = [Point::new(600, 150), Point::new(900, 300)];
    let dialog = whole_frames(view, (glyphs, target), &controls);
    assert_eq!(dialog, 0, "{dialog} allocations in {FRAMES} frames with the new-project dialog");
    close(view);
    for row in [ROW_B, ROW_A] {
        view.handle(&UiEvent::PointerMoved(Point::new(40, row)), &mut actions);
    }
    assert!(view.timer(1_000), "the tooltip shows");
    let tooltip = whole_frames(view, (glyphs, target), &[]);
    assert_eq!(tooltip, 0, "{tooltip} allocations in {FRAMES} frames with the tooltip");
    let _renaming = key(view, Key::Named(NamedKey::F(2)), Modifiers::NONE);
    let rename = whole_frames(view, (glyphs, target), &[]);
    assert_eq!(rename, 0, "{rename} allocations in {FRAMES} frames with a rename in progress");
    close(view); // Esc ends the rename
}

fn sidebar_frames_allocate_nothing() {
    let _profiler = dhat::Profiler::builder().testing().build();
    let keymap = Keymap::new(Platform::Other, &Keybindings::default());
    let style = WindowStyle { platform: Platform::Other, titlebar: TitlebarStyle::Custom };
    let mut view =
        WindowView::new(style, &Settings::default(), Theme::ferrum_dark().unwrap(), keymap);
    let mut glyphs = Glyphs::new(Fonts::new(Family::Embedded, None).unwrap(), 3 << 20);
    let mut actions = Vec::new();
    view.handle(&UiEvent::Resized { size: SIZE, scale_factor: 1.0 }, &mut actions);
    view.prepare(&glyphs, &mut actions).unwrap();
    view.set_model(model());
    let mut pixels = vec![0; (SIZE.0 * SIZE.1) as usize];
    let mut target = Target::new(&mut pixels, SIZE.0, SIZE.1).unwrap();
    let hovering = frames(&mut view, &mut glyphs, &mut target);
    assert_eq!(hovering, 0, "{hovering} allocations in {FRAMES} hover frames");
    let press =
        Click { button: PointerButton::Left, point: Point::new(40, ROW_A), at: Instant::now() };
    view.handle(&UiEvent::Button(press, ButtonState::Pressed), &mut actions);
    let dragging = frames(&mut view, &mut glyphs, &mut target);
    assert_eq!(dragging, 0, "{dragging} allocations in {FRAMES} drag frames");
    let release =
        Click { button: PointerButton::Left, point: Point::new(40, ROW_A), at: Instant::now() };
    view.handle(&UiEvent::Button(release, ButtonState::Released), &mut actions);
    layers_allocate_nothing(&mut view, &mut glyphs, &mut target);
}

fn main() {
    ferrum_testkit::single_test::single_test(
        "sidebar_frames_allocate_nothing",
        sidebar_frames_allocate_nothing,
    );
}
