use ferrum_project::{Layout, SessionKey};
use ferrum_proto::{Bytes, ImageHold, ImagePlacement, List};

use super::super::tests::{AREA, SIZES, cell, panes, three};
use super::*;
use crate::terminal::images::{PLACE, RECORD};

/// Panes of three sessions with images on, as after `Welcome`.
fn shown(minor: u16, settings: &ferrum_config::Settings) -> (Panes, Vec<Action>) {
    let mut panes = panes().with_images(settings);
    panes.set_protocol_minor(minor);
    panes.show(Some(&three()), Some(SessionId(1)));
    let mut out = Vec::new();
    let _moved = panes.lay_out(AREA, SIZES, cell(), &mut out);
    (panes, out)
}

fn images(session: u64, images: &[u32]) -> DaemonMessage {
    let place = |&image| ImagePlacement {
        image,
        line: 0,
        col: 0,
        cols: 1,
        rows: 1,
        skip: (0, 0),
        offset: (0, 0),
        size: (1, 2),
        cell: (10, 20),
        source: [0, 0, 1, 2],
        z: 0,
        hold: ImageHold::Line,
    };
    let placements = List::new(images.iter().map(place).collect()).unwrap();
    DaemonMessage::Images { session_id: SessionId(session), numbering: 0, placements }
}

/// One pixel of the two of an image.
fn pixel(session: u64, image: u32, offset: u32) -> DaemonMessage {
    let (size, session_id) = ((1, 2), SessionId(session));
    let bytes = Bytes::new([9; 4].as_slice());
    DaemonMessage::ImageData { session_id, image, size, original: size, offset, bytes }
}

fn request(session: u64, image: u32, offset: u32) -> [Action; 1] {
    let session_id = SessionId(session);
    [Action::Images(ClientMessage::GetImage { session_id, image, offset })]
}

fn told(out: &[Action]) -> Option<&Action> {
    out.iter().find(|action| matches!(action, Action::Images(ClientMessage::CellSize { .. })))
}

#[test]
fn the_daemon_is_told_the_size_of_the_cells_before_any_session_is_attached() {
    let (mut panes, mut out) = shown(IMAGES_MINOR, &ferrum_config::Settings::default());
    let metrics = cell().metrics;
    let side = |length| u16::try_from(length).unwrap();
    let (width, height) = (side(metrics.width), side(metrics.height));
    let message = Action::Images(ClientMessage::CellSize { width, height });
    assert_eq!(out.first(), Some(&message));
    out.clear();
    let _same = panes.lay_out(AREA, SIZES, cell(), &mut out);
    assert_eq!(out, [], "once");
    let mut larger = cell();
    larger.metrics.height += 1;
    let _moved = panes.lay_out(AREA, SIZES, larger, &mut out);
    let height = height + 1;
    assert_eq!(told(&out), Some(&Action::Images(ClientMessage::CellSize { width, height })));
    out.clear();
    panes.set_protocol_minor(IMAGES_MINOR); // connected again
    let _same = panes.lay_out(AREA, SIZES, larger, &mut out);
    assert!(told(&out).is_some());
}

#[test]
fn an_older_daemon_is_told_nothing_and_neither_with_images_off() {
    let mut settings = ferrum_config::Settings::default();
    assert_eq!(told(&shown(IMAGES_MINOR - 1, &settings).1), None);
    settings.terminal.images = false;
    assert_eq!(told(&shown(IMAGES_MINOR, &settings).1), None);
}

#[test]
fn pixels_are_asked_for_one_piece_at_a_time_over_all_panes() {
    let (mut panes, mut out) = shown(IMAGES_MINOR, &ferrum_config::Settings::default());
    let mut apply = |message: &DaemonMessage| {
        out.clear();
        let needs_frame = panes.apply(message, &mut out).unwrap();
        (needs_frame, out.clone())
    };
    assert_eq!(apply(&images(1, &[5, 6])), (false, request(1, 6, 0).to_vec()), "the top one");
    assert_eq!(apply(&images(2, &[1])), (false, vec![]), "one request at a time");
    assert_eq!(apply(&pixel(1, 6, 0)), (false, request(1, 6, 4).to_vec()));
    assert_eq!(apply(&pixel(1, 6, 4)), (true, request(1, 5, 0).to_vec()), "complete: a frame");
    assert_eq!(apply(&images(1, &[])), (false, vec![]));
    // The answer about an image that is gone still ends the request.
    assert_eq!(apply(&pixel(1, 5, 0)), (false, request(2, 1, 0).to_vec()));
    // And so does one of a pane that went away.
    panes.show(None, Some(SessionId(1)));
    out.clear();
    assert!(!panes.apply(&pixel(2, 1, 0), &mut out).unwrap());
    assert!(!panes.apply(&images(1, &[9]), &mut out).unwrap());
    assert_eq!(out, request(1, 9, 0));
}

/// A piece that nobody waits for changes nothing, and the one asked for is not asked for again.
#[test]
fn only_the_piece_asked_for_ends_the_wait() {
    let (mut panes, mut out) = shown(IMAGES_MINOR, &ferrum_config::Settings::default());
    for message in [images(1, &[1]), pixel(1, 1, 0)] {
        let _frame = panes.apply(&message, &mut out).unwrap();
    }
    out.clear();
    for other in [pixel(2, 1, 4), pixel(1, 2, 4), pixel(1, 1, 0), images(2, &[3])] {
        assert!(!panes.apply(&other, &mut out).unwrap());
        assert_eq!(out, []);
    }
    assert!(panes.apply(&pixel(1, 1, 4), &mut out).unwrap(), "complete");
    assert_eq!(out, request(2, 3, 0));
}

#[test]
fn all_panes_share_one_budget() {
    let (mut panes, mut out) = shown(IMAGES_MINOR, &ferrum_config::Settings::default());
    panes.images.room = 2 * (PLACE + RECORD) + 12; // the pixels of an image and a half
    for message in [images(1, &[1]), images(2, &[2]), pixel(1, 1, 0), pixel(1, 1, 4)] {
        let _frame = panes.apply(&message, &mut out).unwrap();
    }
    out.clear();
    assert!(!panes.apply(&pixel(2, 2, 0), &mut out).unwrap());
    assert_eq!(out, [], "no room: not shown");
    let _frame = panes.apply(&images(1, &[]), &mut out).unwrap();
    assert_eq!(out, request(2, 2, 0), "asked again when another pane frees its own");
}

/// As many places as a session may have, in every pane.
#[test]
fn the_places_of_images_are_part_of_the_budget() {
    let (mut panes, mut out) = shown(IMAGES_MINOR, &ferrum_config::Settings::default());
    panes.images.room = 200_000;
    let many: Vec<u32> = (0..1_024).collect();
    for session in [1, 2, 3, 1, 2] {
        let _frame = panes.apply(&images(session, &many), &mut out).unwrap();
        assert!(panes.image_bytes() <= panes.images.room, "{}", panes.image_bytes());
    }
    assert!(panes.image_bytes() > panes.images.room - PLACE - RECORD);
}

#[test]
fn a_pane_that_closes_leaves_its_room_to_the_others() {
    let (mut panes, mut out) = shown(IMAGES_MINOR, &ferrum_config::Settings::default());
    panes.images.room = 2 * (PLACE + RECORD) + 12;
    let got = [images(1, &[1]), images(2, &[2]), pixel(1, 1, 0), pixel(1, 1, 4), pixel(2, 2, 0)];
    for message in got {
        let _frame = panes.apply(&message, &mut out).unwrap();
    }
    out.clear();
    let _same = panes.lay_out(AREA, SIZES, cell(), &mut out);
    assert_eq!(out, [], "nothing went");
    let second = Layout::Pane { session: SessionKey(2) };
    panes.show(Some(&second), Some(SessionId(2)));
    let _moved = panes.lay_out(AREA, SIZES, cell(), &mut out);
    assert!(out.contains(&request(2, 2, 0)[0]), "{out:?}");
}

#[test]
fn all_windows_share_one_budget() {
    let (mut panes, mut out) = shown(IMAGES_MINOR, &ferrum_config::Settings::default());
    let share = 2 * (PLACE + RECORD) + 8; // the places of two images and the pixels of one
    panes.images.room = 2 * share;
    for message in [images(1, &[1]), images(2, &[2]), pixel(1, 1, 0), pixel(1, 1, 4)] {
        let _frame = panes.apply(&message, &mut out).unwrap();
    }
    for offset in [0, 4] {
        let _frame = panes.apply(&pixel(2, 2, offset), &mut out).unwrap();
    }
    let held = |panes: &Panes| panes.list.iter().map(|p| p.view.images.bytes()).sum::<usize>();
    assert_eq!(held(&panes), share + 8);
    out.clear();
    panes.share_images(2, &mut out);
    assert_eq!(held(&panes), share, "the other half is the new window's");
    let _frame = panes.apply(&answer(&mut out), &mut out).unwrap();
    assert_eq!(out, [], "refused, and not asked for again");
    let mut same = Vec::new();
    panes.share_images(2, &mut same);
    assert_eq!(same, []);
    // The other window closes, or shows no images any more.
    panes.share_images(1, &mut out);
    let mut requests = 0;
    while !out.is_empty() {
        requests += 1;
        let _frame = panes.apply(&answer(&mut out), &mut out).unwrap();
    }
    assert_eq!((requests, held(&panes)), (2, share + 8), "each piece once, nothing else moved");
}

/// The answer to the one request in `out`, taken out of it.
fn answer(out: &mut Vec<Action>) -> DaemonMessage {
    let request = out.pop();
    let Some(Action::Images(ClientMessage::GetImage { session_id, image, offset })) = request
    else {
        panic!("{request:?}")
    };
    assert_eq!(*out, [], "one request at a time");
    pixel(session_id.0, image, offset)
}

/// The daemon sends the places of a session's images once: a window that gets less room keeps
/// those of every pane, whatever pixels another pane has.
#[test]
fn a_smaller_share_takes_pixels_before_places() {
    let (mut panes, mut out) = shown(IMAGES_MINOR, &ferrum_config::Settings::default());
    let one = PLACE + RECORD + 8;
    panes.images.room = 2 * one;
    for message in [images(1, &[1]), pixel(1, 1, 0), pixel(1, 1, 4), images(2, &[2])] {
        let _frame = panes.apply(&message, &mut out).unwrap();
    }
    panes.images.room = 2 * (2 * (PLACE + RECORD)); // half of it is for the places alone
    let placed = |panes: &Panes| panes.list.iter().filter(|p| p.view.images.places() > 0).count();
    assert_eq!(placed(&panes), 2);
    panes.share_images(2, &mut out);
    assert_eq!(placed(&panes), 2);
    assert_eq!(panes.image_bytes(), 2 * (PLACE + RECORD));
}

/// A daemon started anew numbers the images of the same session from the start again, and tells
/// nothing of a session that has none.
#[test]
fn the_images_of_the_daemon_before_are_not_taken_for_those_of_the_next() {
    let (mut panes, mut out) = shown(IMAGES_MINOR, &ferrum_config::Settings::default());
    for message in [images(1, &[1]), pixel(1, 1, 0), pixel(1, 1, 4), images(2, &[7])] {
        let _frame = panes.apply(&message, &mut out).unwrap();
    }
    panes.reconnect();
    assert_eq!(panes.image_bytes(), 0);
    out.clear();
    let _frame = panes.apply(&images(1, &[1]), &mut out).unwrap();
    assert_eq!(out, request(1, 1, 0), "its own image, though one was asked for before");
}
