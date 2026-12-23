//! The scrollbar's geometry: the thumb, the marks, the pointer on it.

use ferrum_proto::Modes;

use super::super::tests::{TOP, view};
use super::*;

fn with_history(modes: Modes, first: u64) -> TerminalView {
    let (mut view, _) = view(modes);
    view.scrollbar.set_first_line(0, first);
    view
}

fn scroll(view: &mut TerminalView, lines: i64) {
    view.scroll_history(lines, &mut Vec::new());
}

#[test]
fn the_thumb_shows_where_the_view_is() {
    let mut view = with_history(Modes::default(), 0);
    let live = view.track(Scale::ONE).unwrap();
    assert_eq!(live.rect.right(), view.pane().right());
    assert_eq!(live.rect.width, 6);
    assert_eq!(live.thumb.bottom(), live.rect.bottom(), "live: at the bottom");
    let rows = u64::from(view.grid_size().unwrap().rows);
    let share = u64::from(live.rect.height) * rows / (TOP + rows);
    assert_eq!(u64::from(live.thumb.height), share, "as much of the bar as is on view");
    scroll(&mut view, i64::try_from(TOP).unwrap());
    let oldest = view.track(Scale::ONE).unwrap();
    assert_eq!(oldest.thumb.y, oldest.rect.y, "the oldest line: at the top");
}

#[test]
fn a_long_history_keeps_a_thumb_to_grab_and_marks_in_the_bar() {
    let mut view = with_history(Modes::default(), 0);
    view.select.top = Some((0, u64::MAX / 2));
    let track = view.track(Scale::ONE).unwrap();
    assert_eq!(track.thumb.height, MIN_THUMB);
    assert_eq!(track.thumb.bottom(), track.rect.bottom());
    assert_eq!(track.y_of(0), track.rect.y);
    assert!(track.y_of(u64::MAX) <= track.rect.bottom());
}

#[test]
fn there_is_no_bar_without_history_or_on_the_alternate_screen() {
    assert_eq!(with_history(Modes::default(), TOP).track(Scale::ONE), None);
    assert_eq!(with_history(Modes::ALT_SCREEN, 0).track(Scale::ONE), None);
    let mut view = with_history(Modes::default(), 0);
    view.select.top = Some((1, TOP)); // renumbered: the oldest line is not known
    assert_eq!(view.track(Scale::ONE), None);
}

#[test]
fn dragging_the_thumb_reaches_both_ends() {
    let mut view = with_history(Modes::default(), 0);
    let track = view.track(Scale::ONE).unwrap();
    let at = |y| Point::new(track.rect.x + 1, y);
    let mut out = Vec::new();
    assert_eq!(
        view.press_scrollbar(at(track.thumb.y + 5), Scale::ONE, &mut out),
        Some(Grab::Thumb(5))
    );
    assert_eq!(out.len(), 0, "taking the thumb does not scroll");
    view.drag_scrollbar(0, 5, Scale::ONE, &mut out);
    assert_eq!(u64::from(view.offset()), TOP);
    view.drag_scrollbar(u32::MAX, 5, Scale::ONE, &mut out);
    assert_eq!(view.offset(), 0);
    // A press beside the thumb brings its middle there.
    let grab = view.press_scrollbar(at(track.rect.y + 100), Scale::ONE, &mut out);
    assert_eq!(grab, Some(Grab::Thumb(track.thumb.height / 2)));
    let middle = view.track(Scale::ONE).unwrap().thumb.y + track.thumb.height / 2;
    assert!(middle.abs_diff(track.rect.y + 100) <= 3, "{middle}");
}

#[test]
fn the_pointer_shows_the_bar_only_beside_the_text() {
    let mut view = with_history(Modes::default(), 0);
    let track = view.track(Scale::ONE).unwrap();
    let grid = view.grid().unwrap();
    let text_end = grid.x + u32::from(grid.cols) * grid.metrics.width;
    assert!(!view.hover_scrollbar(Some(Point::new(text_end - 1, 100)), Scale::ONE));
    assert!(!view.is_bar_wanted());
    assert!(view.hover_scrollbar(Some(Point::new(track.rect.x, 100)), Scale::ONE));
    assert!(view.is_bar_wanted() && view.needs_marks());
    assert!(view.ask_prompts(&mut Vec::new()));
    assert!(!view.needs_marks(), "asked for once");
    assert!(view.hover_scrollbar(None, Scale::ONE));
    assert!(!view.is_bar_wanted());
}
