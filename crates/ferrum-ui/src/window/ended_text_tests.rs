//! What the cards of ended sessions say is on screen whole, whatever the size of their panes
//! (`docs/09` §12: "reason, command", "Process exited (code)"): changing its last character
//! changes the pixels.
#![cfg(not(miri))] // tiny-skia, as the other paint tests

use ferrum_project::{Axis, Layout, SessionKey, Side};
use ferrum_proto::DaemonMessage;
use ferrum_render::Rgb;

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

/// The pointer brings the whole text of another pane's card, and takes it with it.
#[test]
fn a_panel_follows_the_pointer_over_the_cards() {
    let (mut pane, _) = painted(PLACES[3], failed("no such file", "fihs"));
    pane.view.set_model(Model { focused: Some(SessionId(2)), ..pane.view.model().clone() });
    pane.view.prepare(&pane.glyphs, &mut Vec::new()).unwrap();
    assert!(pane.view.ended_details().is_none());
    let card = pane.view.ended.cards[0].rect();
    let mut has_panel = |x, y| {
        let out = pane.event(&UiEvent::PointerMoved(Point::new(x, y)));
        assert!(out.contains(&Action::Redraw), "{out:?}");
        pane.view.ended_details().is_some()
    };
    assert!(has_panel(card.x + 1, card.y + 1));
    assert!(!has_panel(card.x + 1, card.y - 30));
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

/// `docs/09` §12 "Session exited → dim terminal": every pixel of the rows, those of the images
/// and the cursor too, and nothing of it blinks.
#[test]
fn the_whole_terminal_is_dimmed() {
    const SIZE: (u32, u32) = (1_000, 700);
    let show = |state| {
        let mut pane = Pane::new(SIZE, None);
        let _asked = change(&mut pane, |entry| entry.state = state);
        let viewport = pane.view.terminal().unwrap().grid_size().unwrap();
        let mut screen = tests::snapshot(SessionId(1), viewport, ferrum_proto::Modes::default());
        if let DaemonMessage::Snapshot(screen) = &mut screen {
            screen.cursor.is_blinking = true;
        }
        for message in image().into_iter().chain([screen]) {
            pane.view.apply(&message, &mut Vec::new()).unwrap();
        }
        let mut pixels = vec![0; (SIZE.0 * SIZE.1) as usize];
        let mut target = ferrum_render::Target::new(&mut pixels, SIZE.0, SIZE.1).unwrap();
        pane.view.paint(&mut pane.glyphs, &mut target, 0);
        (pane, pixels)
    };
    let (running, bright) = show(SessionState::Running);
    let (ended, dim) = show(SessionState::Exited);
    assert!(running.view.cursor_blink().is_some() && ended.view.cursor_blink().is_none());
    let background = running.view.panes.background();
    let area = ended.view.terminal().unwrap().pane();
    let (mut colors, mut wrong) = (std::collections::HashSet::new(), 0);
    for (x, y) in (area.y..area.bottom()).flat_map(|y| (area.x..area.right()).map(move |x| (x, y)))
    {
        let at = (y * SIZE.0 + x) as usize;
        let [_, r, g, b] = bright[at].to_be_bytes();
        let wanted = crate::theme::blend(Rgb::new(r, g, b), background, 66).pixel().to_be_bytes();
        let is_near = |(a, b): (u8, u8)| a.abs_diff(b) <= 2; // rounded twice
        wrong += usize::from(!wanted.into_iter().zip(dim[at].to_be_bytes()).all(is_near));
        colors.insert(bright[at]);
    }
    assert_eq!(wrong, 0, "pixels not as dim as dim text");
    for color in [IMAGE, running.view.theme.terminal.cursor.pixel()] {
        assert!(colors.contains(&color), "{color:x} was there");
    }
}

/// The color of the image of [`image`].
const IMAGE: u32 = 0x00_C8_64_0A;

/// An image over two cells of the third row, and the numbering it needs.
fn image() -> [DaemonMessage; 3] {
    let session_id = SessionId(1);
    let place = ferrum_proto::ImagePlacement {
        image: 1,
        line: 2,
        col: 4,
        cols: 2,
        rows: 1,
        skip: (0, 0),
        offset: (0, 0),
        size: (20, 20),
        cell: (10, 20),
        source: [0, 0, 1, 1],
        z: 0,
        hold: ferrum_proto::ImageHold::Line,
    };
    let placements = ferrum_proto::List::new(vec![place]).unwrap();
    let bytes = ferrum_proto::Bytes::new([0xC8, 0x64, 0x0A, 0xFF].as_slice());
    let size = (1, 1);
    [
        DaemonMessage::ScreenTop { session_id, numbering: 0, line: 0 },
        DaemonMessage::Images { session_id, numbering: 0, placements },
        DaemonMessage::ImageData { session_id, image: 1, size, original: size, offset: 0, bytes },
    ]
}

/// The panel of one pane's card can reach the corner of another pane: what is said there comes
/// before the `…` of that pane, and so does a click.
#[test]
fn no_menu_button_lies_over_a_panel() {
    let place = ((560, 150), Some(Axis::Horizontal));
    let button = |edit: fn(&mut SessionEntry)| {
        let (mut pane, _) = painted(place, edit);
        let other = pane.view.panes.geometry.frame_of(SessionId(2)).unwrap().rect;
        let _over = pane.event(&UiEvent::PointerMoved(Point::new(other.x + 9, other.y + 9)));
        (pane.view.ended_details().is_some(), pane.view.more_button().is_some())
    };
    assert_eq!(button(|_| {}), (false, true));
    let failed = |entry: &mut SessionEntry| failed(&"no such file ".repeat(9), "fihs -l")(entry);
    assert_eq!(button(failed), (true, false));
}
