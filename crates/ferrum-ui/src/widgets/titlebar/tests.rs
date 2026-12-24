//! The titlebar's hit tests and clicks.

use super::*;

const BAR: Rect = Rect::new(0, 0, 1440, 36);

#[test]
fn controls_sit_at_the_right_on_linux_and_windows() {
    let titlebar = Titlebar::new(Platform::Other, 24);
    let hit = |x, y| titlebar.hit(BAR, Scale::ONE, 200, Point::new(x, y));
    assert_eq!(hit(1439, 10), Some(TitleHit::Close));
    assert_eq!(hit(1440 - 46 - 1, 10), Some(TitleHit::Maximize));
    assert_eq!(hit(1440 - 3 * 46, 10), Some(TitleHit::Minimize));
    assert_eq!(hit(300, 10), Some(TitleHit::Drag));
    assert_eq!(hit(300, 36), None);
    let mac = Titlebar::new(Platform::Mac, 24);
    assert_eq!(mac.hit(BAR, Scale::ONE, 200, Point::new(1439, 10)), Some(TitleHit::Drag));
}

fn click(button: PointerButton, at: Instant) -> Click {
    Click { button, point: Point::new(9, 9), at }
}

#[test]
fn double_click_maximizes_and_right_click_opens_the_menu() {
    let mut titlebar = Titlebar::new(Platform::Other, 24);
    let mut out = Vec::new();
    let start = Instant::now();
    let limit = Duration::from_millis(500);
    let second = start + Duration::from_millis(200);
    let late = second + Duration::from_millis(600);
    for at in [start, second, late] {
        titlebar.press(TitleHit::Drag, click(PointerButton::Left, at), limit, &mut out);
    }
    titlebar.press(TitleHit::Drag, click(PointerButton::Right, late), limit, &mut out);
    let expected = [
        Action::DragWindow,
        Action::ToggleMaximize,
        Action::DragWindow,
        Action::WindowMenu(Point::new(9, 9)),
    ];
    assert_eq!(out, expected);
}

#[test]
fn controls_act_on_release_over_themselves() {
    let mut titlebar = Titlebar::new(Platform::Other, 24);
    let mut out = Vec::new();
    let (now, limit) = (Instant::now(), Duration::from_millis(500));
    titlebar.press(TitleHit::Close, click(PointerButton::Left, now), limit, &mut out);
    titlebar.release(Some(TitleHit::Minimize), &mut out);
    assert_eq!(out, []);
    for hit in [TitleHit::Close, TitleHit::Search] {
        titlebar.press(hit, click(PointerButton::Left, now), limit, &mut out);
        titlebar.release(Some(hit), &mut out);
    }
    assert_eq!(out, [Action::CloseWindow, Action::Command(Command::CommandPalette)]);
}

#[test]
fn hover_changes_the_cursor_once() {
    let mut titlebar = Titlebar::new(Platform::Other, 24);
    let mut out = Vec::new();
    assert!(titlebar.hover(Some(TitleHit::Close), &mut out));
    assert!(!titlebar.hover(Some(TitleHit::Close), &mut out));
    assert!(titlebar.hover(None, &mut out));
    assert_eq!(
        out,
        [Action::SetCursor(CursorIcon::Pointer), Action::SetCursor(CursorIcon::Default)]
    );
}

/// `docs/11` §4.1: macOS hides the traffic lights in fullscreen, and the title takes their room.
#[test]
fn the_title_starts_at_the_edge_only_in_fullscreen_on_macos() {
    let left = |platform, state| {
        let titlebar = Titlebar::new(platform, 24);
        let area = titlebar.parts(BAR, Scale::ONE, 200).title;
        let title = titlebar.title_area(area, Scale::ONE, state);
        assert_eq!(title.right(), area.right(), "the palette button stays");
        title.x
    };
    assert_eq!(left(Platform::Mac, WindowState::Normal), 76);
    assert_eq!(left(Platform::Mac, WindowState::Maximized), 76);
    assert_eq!(left(Platform::Mac, WindowState::Fullscreen), 12);
    assert_eq!(left(Platform::Other, WindowState::Fullscreen), 12);
}
