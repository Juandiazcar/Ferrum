use ferrum_config::{Keybindings, Settings};
use ferrum_proto::{Bytes, IMAGES_MINOR, ImageHold, ImagePlacement, List, SessionId};
use ferrum_render::Glyphs;
use ferrum_render::font::{Family, Fonts};
use ferrum_ui::layout::{Platform, TitlebarStyle};
use ferrum_ui::model::Model;
use ferrum_ui::{Action, Keymap, Theme, UiEvent, WindowStyle, WindowView};

use super::*;

/// The pieces of each image: rows of one pixel.
const PIECES: u32 = 16;

/// A window that shows `session` alone, connected.
fn window(session: u64, glyphs: &Glyphs) -> WindowView {
    let keymap = Keymap::new(Platform::Other, &Keybindings::default());
    let style = WindowStyle { platform: Platform::Other, titlebar: TitlebarStyle::Custom };
    let mut view =
        WindowView::new(style, &Settings::default(), Theme::ferrum_dark().unwrap(), keymap);
    view.set_protocol_minor(IMAGES_MINOR);
    let mut out = Vec::new();
    view.handle(&UiEvent::Resized { size: (400, 300), scale_factor: 1.0 }, &mut out);
    view.set_model(Model { focused: Some(SessionId(session)), ..Model::default() });
    view.prepare(glyphs, &mut out).unwrap();
    view
}

fn images(session: u64) -> DaemonMessage {
    let place = ImagePlacement {
        image: 7,
        line: 0,
        col: 0,
        cols: 1,
        rows: 1,
        skip: (0, 0),
        offset: (0, 0),
        size: (1, PIECES),
        cell: (10, 20),
        source: [0, 0, 1, PIECES],
        z: 0,
        hold: ImageHold::Line,
    };
    let placements = List::new(vec![place]).unwrap();
    DaemonMessage::Images { session_id: SessionId(session), numbering: 0, placements }
}

fn piece(request: &ClientMessage) -> DaemonMessage {
    let ClientMessage::GetImage { session_id, image, offset } = *request else {
        panic!("{request:?}")
    };
    let (size, bytes) = ((1, PIECES), Bytes::new([9; 4].as_slice()));
    DaemonMessage::ImageData { session_id, image, size, original: size, offset, bytes }
}

/// Two windows load an image each, of the same number, at once: every piece is asked for once,
/// and never two of them together, as the daemon remembers only the last request.
#[test]
fn two_windows_ask_for_each_piece_once() {
    let glyphs = Glyphs::new(Fonts::new(Family::Embedded, None).unwrap(), 1 << 20);
    let mut windows: Vec<_> = (1..=2).map(|number| window(number, &glyphs)).collect();
    let mut requests = Requests::default();
    let (mut under_way, mut sent, mut complete) = (None, 0, 0);
    let mut out = Vec::new();
    for (number, view) in (1..).zip(&mut windows) {
        let _frame = view.apply(&images(number.into()), &mut out).unwrap();
        for action in out.drain(..) {
            let Action::Images(request) = action else { continue };
            if requests.ask(number, request.clone()) {
                assert_eq!(under_way.replace(request), None);
            }
        }
    }
    while let Some(request) = under_way.take() {
        sent += 1;
        assert!(sent <= 2 * PIECES, "asked again for what it has");
        let answer = piece(&request);
        let number = requests.answered(&answer).unwrap();
        assert_eq!(requests.answered(&answer), None, "a piece nobody asked for");
        under_way = requests.next().cloned();
        let view = &mut windows[usize::try_from(number - 1).unwrap()];
        complete += u32::from(view.apply(&answer, &mut out).unwrap());
        for action in out.drain(..) {
            let Action::Images(request) = action else { continue };
            if requests.ask(number, request.clone()) {
                assert_eq!(under_way.replace(request), None);
            }
        }
    }
    assert_eq!((sent, complete), (2 * PIECES, 2));
}
