//! The messages protocol 1.6 adds (images), for the golden bytes of `golden.rs`.

use ferrum_proto::{
    Bytes, ClientMessage, DaemonMessage, ImageHold, ImagePlacement, List, SessionId,
};

const SESSION: SessionId = SessionId(7);

/// The client messages of 1.6.
pub(crate) fn client() -> Vec<(&'static str, ClientMessage)> {
    use ClientMessage as M;
    vec![
        ("cell_size", M::CellSize { width: 10, height: 20 }),
        ("get_image", M::GetImage { session_id: SESSION, image: 3, offset: 65_536 }),
    ]
}

/// The daemon messages of 1.6.
pub(crate) fn daemon() -> Vec<(&'static str, DaemonMessage)> {
    let placement = ImagePlacement {
        image: 3,
        line: 70_000,
        col: 4,
        cols: 12,
        rows: 6,
        skip: (1, 5),
        offset: (2, 3),
        size: (118, 77),
        cell: (10, 20),
        source: [0, 0, 640, 480],
        z: -1,
        hold: ImageHold::Line,
    };
    let images = DaemonMessage::Images {
        session_id: SESSION,
        numbering: 2,
        placements: List::new(vec![placement]).unwrap_or_default(),
    };
    let pixels = DaemonMessage::ImageData {
        session_id: SESSION,
        image: 3,
        size: (1, 2),
        original: (640, 480),
        offset: 4,
        bytes: Bytes::new([1, 2, 3, 255]),
    };
    vec![("images", images), ("image_data", pixels)]
}

/// What an image hangs on.
pub(crate) fn holds() -> Vec<(&'static str, ImageHold)> {
    vec![("line", ImageHold::Line), ("cells", ImageHold::Cells)]
}
