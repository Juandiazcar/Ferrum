//! Images (FR-TERM-012, FR-TERM-013): decoded on the worker while their session waits, kept within
//! the budget, announced and sent in pieces, and to clients that know them only.

use ferrum_proto::{
    Attrs, IMAGES_MINOR, ImagePlacement, ImportMode, MAX_IMAGE_PIECE_BYTES, TransferResult,
};

use super::*;

/// The size of the cells the test's window shows.
const CELL: ClientMessage = ClientMessage::CellSize { width: 10, height: 20 };

impl Rig {
    /// A client that shows images, and its session.
    fn viewer(&mut self) -> (TestClient, SessionId) {
        let mut client = self.connect(PROTOCOL_VERSION);
        self.send(&client, &CELL);
        let id = self.session(&mut client);
        (client, id)
    }

    fn held(&self, id: SessionId) -> usize {
        self.daemon.sessions[&id].pictures.bytes()
    }

    /// Asks for every piece of image `image` and returns its size and pixels.
    fn fetch(
        &mut self,
        client: &mut TestClient,
        session_id: SessionId,
        image: u32,
    ) -> ((u32, u32), Vec<u8>) {
        let mut pixels = Vec::new();
        loop {
            let offset = u32::try_from(pixels.len()).unwrap();
            self.send(client, &ClientMessage::GetImage { session_id, image, offset });
            let got = self.wait(
                client,
                "a piece",
                |m| matches!(m, DaemonMessage::ImageData { offset: at, .. } if *at == offset),
            );
            let DaemonMessage::ImageData { size, bytes, .. } = got else { unreachable!() };
            assert!(bytes.as_slice().len() <= MAX_IMAGE_PIECE_BYTES);
            pixels.extend_from_slice(bytes.as_slice());
            if pixels.len() >= size.0 as usize * size.1 as usize * 4 {
                return (size, pixels);
            }
        }
    }
}

impl TestClient {
    /// The images of the last `Images`, if one came.
    fn images(&mut self) -> Option<Vec<ImagePlacement>> {
        self.receive();
        self.got.iter().rev().find_map(|message| match message {
            DaemonMessage::Images { placements, .. } => Some(placements.as_slice().to_vec()),
            _ => None,
        })
    }

    /// Whether any row it got marks a cell of an image.
    fn has_marks(&self) -> bool {
        let blocks = self.got.iter().filter_map(|message| match message {
            DaemonMessage::Damage(damage) => Some(&damage.rows),
            DaemonMessage::Snapshot(snapshot) => Some(&snapshot.rows),
            _ => None,
        });
        let mut cells =
            blocks.flat_map(|rows| rows.rows().map(Result::unwrap)).flat_map(|row| row.1);
        cells.any(|cell| cell.unwrap().style.attrs.contains(Attrs::IMAGE))
    }
}

/// A sixel image of `cols` by `rows` cells.
fn sixel(cols: usize, rows: usize) -> String {
    let band = format!("!{}~-", cols * 10);
    format!("\x1bP7q#1;2;100;0;0{}\x1b\\", band.repeat(rows * 20 / 6))
}

#[test]
fn an_image_is_announced_before_its_rows_and_its_pixels_come_in_pieces() {
    let mut rig = Rig::new();
    let (mut client, id) = rig.viewer();
    assert_eq!(client.images(), None, "nothing about images before the first one");
    rig.print(&client, id, &format!("{}after", sixel(15, 4)), "after");
    let images = client.images().unwrap();
    assert_eq!((images.len(), images[0].cols, images[0].rows), (1, 15, 4));
    assert!(client.has_marks());
    let announced = client.got.iter().position(|m| matches!(m, DaemonMessage::Images { .. }));
    let marked = client.got.iter().rposition(|m| matches!(m, DaemonMessage::Damage(_)));
    assert!(announced < marked);
    let (size, pixels) = rig.fetch(&mut client, id, images[0].image);
    assert_eq!(size, (150, 78));
    assert_eq!(pixels, [255, 0, 0, 255].repeat(150 * 78));
    let old = rig.fetch(&mut client, id, 9_999);
    assert_eq!(old, ((0, 0), Vec::new()), "an unknown image is answered too");
}

#[test]
fn output_after_an_image_waits_for_it_and_other_sessions_do_not() {
    let mut rig = Rig::new();
    let (mut client, slow) = rig.viewer();
    let fast = rig.session(&mut client);
    // 16 million pixels in a few bytes.
    let image = format!("\x1bPq!4000~{}\x1b\\behind", "-!4000~".repeat(600));
    let input = ClientMessage::Input { session_id: slow, bytes: Bytes::new(image.into_bytes()) };
    rig.send(&client, &input);
    rig.until("the image to be decoded", |rig| rig.daemon.sessions[&slow].pictures.is_busy());
    assert!(!rig.daemon.sessions[&slow].term.as_deref().unwrap().dump().contains("behind"));
    rig.print(&client, fast, "other", "other");
    assert!(rig.daemon.sessions[&slow].pictures.is_busy(), "the other session went first");
    rig.print(&client, slow, "", "behind");
    assert_eq!(client.images().unwrap().len(), 1);
}

#[test]
fn the_images_of_all_sessions_share_one_budget() {
    let mut rig = Rig::new();
    let (mut client, first) = rig.viewer();
    let second = rig.session(&mut client);
    let room = rig.daemon.config.image_room();
    // A large image fills the budget alone, scaled down.
    rig.print(&client, first, &format!("{}one", sixel(100, 50)), "one");
    assert!(rig.held(first) <= room && rig.held(first) > room / 2, "{}", rig.held(first));
    rig.print(&client, second, &format!("{}two", sixel(100, 50)), "two");
    assert_eq!(rig.held(first), 0, "the oldest one went");
    assert!(rig.held(second) > room / 2);
    let term = rig.daemon.sessions[&first].term.as_deref().unwrap();
    assert_eq!(term.image_placements(), [], "and is not shown any more");
}

#[test]
fn pixels_are_freed_with_the_image() {
    let mut rig = Rig::new();
    let (mut client, id) = rig.viewer();
    rig.print(&client, id, &format!("{}shown", sixel(2, 2)), "shown");
    assert!(rig.held(id) > 0);
    rig.print(&client, id, "\x1b[2Jcleared", "cleared");
    assert_eq!((rig.held(id), client.images()), (0, Some(Vec::new())));
}

#[test]
fn an_image_survives_a_restart_and_a_resize_of_its_session() {
    let mut rig = Rig::new();
    let (mut client, id) = rig.viewer();
    rig.print(&client, id, &format!("{}shown", sixel(2, 2)), "shown");
    let held = rig.held(id);
    let viewport = Viewport { cols: 30, rows: 6 };
    rig.send(&client, &ClientMessage::Resize { session_id: id, viewport });
    rig.turn();
    rig.send(&client, &ClientMessage::Restart { session_id: id });
    rig.turn();
    assert_eq!((rig.held(id), client.images().unwrap().len()), (held, 1));
}

#[test]
fn an_older_client_gets_neither_images_nor_marks() {
    let mut rig = Rig::new();
    let (mut client, id) = rig.viewer();
    let version = ProtocolVersion { minor: IMAGES_MINOR - 1, ..PROTOCOL_VERSION };
    let mut old = rig.connect(version);
    rig.attach(&mut old, id);
    rig.print(&client, id, &format!("{}shown", sixel(2, 2)), "shown");
    assert!(client.images().is_some() && client.has_marks());
    assert!(old.images().is_none() && !old.has_marks());
    rig.send(&old, &ClientMessage::GetImage { session_id: id, image: 1, offset: 0 });
    rig.turn();
    old.receive();
    assert!(!old.got.iter().any(|m| matches!(m, DaemonMessage::ImageData { .. })));
}

#[test]
fn programs_are_told_of_images_once_a_client_shows_them() {
    let mut rig = Rig::new();
    let mut client = rig.connect(PROTOCOL_VERSION);
    let id = rig.session(&mut client);
    rig.print(&client, id, &format!("{}none", sixel(2, 2)), "none");
    assert_eq!((rig.held(id), client.images()), (0, None));
    rig.send(&client, &CELL);
    rig.print(&client, id, &format!("{}some", sixel(2, 2)), "some");
    assert!(rig.held(id) > 0);
    let pty = rig.daemon.sessions[&id].pty.as_ref().unwrap();
    assert_eq!(pty.resize.size().cell, (10, 20));
}

#[test]
fn images_switched_off_are_ignored() {
    let mut rig = Rig::new();
    rig.daemon.config.settings.terminal.images = false;
    let (mut client, id) = rig.viewer();
    rig.print(&client, id, &format!("{}none", sixel(2, 2)), "none");
    assert_eq!((rig.held(id), client.images()), (0, None));
}

/// An import that replaces the projects closes their sessions: the pixels go with them, and so does
/// an image the worker still decodes.
#[test]
fn an_import_that_replaces_a_session_frees_its_images() {
    let mut rig = Rig::new();
    let (mut client, shown) = rig.viewer();
    let decoding = rig.session(&mut client);
    rig.print(&client, shown, &format!("{}shown", sixel(2, 2)), "shown");
    assert!(rig.held(shown) > 0);
    let image = format!("\x1bPq!4000~{}\x1b\\", "-!4000~".repeat(600));
    let input =
        ClientMessage::Input { session_id: decoding, bytes: Bytes::new(image.into_bytes()) };
    rig.send(&client, &input);
    rig.until("the image to be decoded", |rig| rig.daemon.sessions[&decoding].pictures.is_busy());
    transfers::stage_project(&rig.dir, 7, "bash");
    let mode = ImportMode::Replace;
    rig.send(&client, &ClientMessage::ImportProjects { request: 1, transfer: 7, mode });
    let is_answer = |m: &DaemonMessage| matches!(m, DaemonMessage::Transferred { .. });
    let answer = rig.wait(&mut client, "the import", is_answer);
    assert_eq!(answer, DaemonMessage::Transferred { request: 1, result: TransferResult::Done });
    rig.until("the session", |rig| rig.daemon.sessions.len() == 1);
    let left = &rig.daemon.sessions.values().next().unwrap().pictures;
    assert!(left.bytes() == 0 && !left.is_busy());
}
