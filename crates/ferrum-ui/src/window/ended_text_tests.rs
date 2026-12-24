//! What the cards of ended sessions say is on screen whole, whatever the size of their panes
//! (`docs/09` §12: "reason, command", "Process exited (code)"): changing its last character
//! changes the pixels.
#![cfg(not(miri))] // tiny-skia, as the other paint tests

use ferrum_project::{Axis, Layout, SessionKey, Side};

use super::ended_tests::change;
use super::pane_tests::Pane;
use super::*;
use crate::model::{SessionEntry, SessionState, StartFailure};

/// A window and how its panes are split.
type Place = ((u32, u32), Option<Axis>);

/// One pane, a half of a window at its side, and halves of a low one: the last has room for the
/// buttons only.
const PLACES: [Place; 5] = [
    ((1_000, 700), None),
    ((820, 600), Some(Axis::Horizontal)),
    ((1_000, 330), Some(Axis::Vertical)),
    ((1_000, 210), Some(Axis::Vertical)),
    ((560, 210), Some(Axis::Vertical)),
];

/// What the window shows at `place` after `edit` changed its first session.
fn painted((size, axis): Place, edit: impl FnOnce(&mut SessionEntry)) -> (Pane, Vec<u32>) {
    let layout = axis.map(|axis| {
        let mut layout = Layout::Pane { session: SessionKey(1) };
        let (first, second) = (SessionKey(1), SessionKey(2));
        assert!(layout.split(first, second, axis, Side::After));
        layout
    });
    let mut pane = Pane::new(size, layout);
    let _asked = change(&mut pane, edit);
    let mut pixels = vec![0; (size.0 * size.1) as usize];
    let mut target = ferrum_render::Target::new(&mut pixels, size.0, size.1).unwrap();
    pane.view.paint(&mut pane.glyphs, &mut target, 0);
    (pane, pixels)
}

fn failed(reason: &str, command: &str) -> impl FnOnce(&mut SessionEntry) + use<> {
    let failure = StartFailure { reason: reason.to_owned(), command: command.to_owned() };
    |entry| {
        entry.state = SessionState::Failed;
        entry.details.start_failure = Some(failure);
    }
}

#[test]
fn the_whole_reason_and_command_are_shown() {
    const REASON: &str = "the working directory /home/somebody/projects/helpdesk is not there ";
    const COMMAND: &str = "/opt/homebrew/bin/fish --login --init-command somewhere ";
    let text = |end: &str| (format!("{REASON}{end}"), format!("{COMMAND}{end}"));
    let ((reason, command), (other_reason, other_command)) = (text("x"), text("y"));
    for place in PLACES {
        let (pane, shown) = painted(place, failed(&reason, &command));
        assert!(shown != painted(place, failed(&other_reason, &command)).1, "{place:?} reason");
        assert!(shown != painted(place, failed(&reason, &other_command)).1, "{place:?} command");
        let window = pane.view.layout.window;
        let details = pane.view.ended_details().map(|(_, details)| details.rect);
        let is_inside = |r: Rect| r.right() <= window.right() && r.bottom() <= window.bottom();
        assert!(details.is_none_or(is_inside), "{place:?} {details:?}");
    }
}

#[test]
fn a_panel_has_the_text_only_where_the_pane_has_no_room() {
    let has_panel = |place| {
        let (pane, _) = painted(place, failed("not found: there is no such file here", "fihs -l"));
        pane.view.ended_details().is_some()
    };
    assert_eq!(PLACES.map(has_panel), [false, false, false, true, true]);
}

#[test]
fn how_a_program_ended_and_its_code_are_shown() {
    let ended = |state, code| {
        move |entry: &mut SessionEntry| (entry.state, entry.chips.exit_code) = (state, code)
    };
    for place in PLACES {
        // The sidebar shows the code as well: only the panes are compared.
        let panes = |edit| {
            let (pane, pixels) = painted(place, edit);
            let area = pane.view.layout.terminal;
            let width = pane.view.layout.window.width as usize;
            let rows = pixels.chunks(width).skip(area.y as usize).take(area.height as usize);
            rows.flat_map(|row| row[area.x as usize..].to_vec()).collect::<Vec<_>>()
        };
        let exited = panes(ended(SessionState::Exited, Some(3)));
        assert!(exited != panes(ended(SessionState::Exited, Some(4))), "{place:?}");
        let unknown = panes(ended(SessionState::Exited, None));
        assert!(exited != unknown && unknown != panes(ended(SessionState::Killed, None)));
    }
}
