//! Images (FR-TERM-012, FR-TERM-013): decoded on the worker while their session waits, kept within
//! the budget, announced and sent in pieces, and to clients that know them only.

use ferrum_proto::{
    Attrs, IMAGES_MINOR, ImagePlacement, ImportMode, MAX_IMAGE_PIECE_BYTES, TransferResult,
};

use super::*;
use crate::session::pictures::{TRANSFER_LIMIT, TRANSFER_TIMEOUT};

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

    /// Sends `bytes` through session `id`, however long that takes to parse.
    fn feed(&mut self, client: &TestClient, id: SessionId, bytes: impl Into<Vec<u8>>) {
        let bytes: Vec<u8> = bytes.into();
        for part in bytes.chunks(60_000) {
            let bytes = Bytes::new(part);
            self.send(client, &ClientMessage::Input { session_id: id, bytes });
            self.turn();
        }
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
    assert_eq!(room, 3 * 1_024 * 1_024 / 2, "docs/03: 3 MiB, half of them the window's");
    // A large image fills the budget alone, scaled down.
    rig.print(&client, first, &format!("{}one", sixel(100, 50)), "one");
    assert!(rig.held(first) <= room && rig.held(first) > room / 2, "{}", rig.held(first));
    rig.print(&client, second, &format!("{}two", sixel(100, 50)), "two");
    assert_eq!(rig.held(first), 0, "the oldest one went");
    assert!(rig.held(second) > room / 2);
    let term = rig.daemon.sessions[&first].term.as_deref().unwrap();
    assert_eq!(term.image_placements(), [], "and is not shown any more");
}

/// An image being sent keeps its memory for some seconds without another piece, with no timer
/// before and after.
#[test]
fn an_image_nobody_sends_to_its_end_is_given_up() {
    let mut rig = Rig::new();
    let (client, id) = rig.viewer();
    rig.feed(&client, id, "\x1b_Ga=T,i=1,s=9,v=9,m=1;\x1b\\");
    let chunk = format!("\x1b_Gm=1;{}\x1b\\", "A".repeat(40_000));
    rig.feed(&client, id, chunk.clone());
    let used = |rig: &Rig| rig.daemon.image_room.used();
    rig.until("the piece", |rig| used(rig) >= 30_000);
    rig.pass(TRANSFER_TIMEOUT * 3 / 4);
    rig.feed(&client, id, chunk);
    rig.until("the next piece", |rig| used(rig) >= 60_000);
    let deadline = rig.daemon.sessions[&id].transfer_deadline().unwrap();
    assert!(rig.daemon.deadline().unwrap() <= deadline);
    rig.pass(TRANSFER_TIMEOUT * 3 / 4);
    rig.turn();
    assert!(used(&rig) >= 60_000, "its time began again with the piece");
    rig.pass(TRANSFER_TIMEOUT / 2);
    rig.turn();
    assert_eq!(rig.daemon.sessions[&id].transfer_deadline(), None);
    assert!(used(&rig) < 4_096, "what the program is told about: {}", used(&rig));
}

/// A session whose program sends a byte now and then does not keep the room of the images: what it
/// has on its way is one image, which ends after a time in any case.
#[test]
fn an_image_that_comes_a_byte_at_a_time_is_given_up_too() {
    let mut rig = Rig::new();
    let (client, slow) = rig.viewer();
    rig.feed(&client, slow, "\x1b_Ga=T,i=1,s=9,v=9,m=1;\x1b\\");
    let chunk = format!("\x1b_Gm=1;{}\x1b\\", "A".repeat(40_000));
    let used = |rig: &Rig| rig.daemon.image_room.used();
    (0..10).for_each(|_| rig.feed(&client, slow, chunk.clone()));
    rig.until("the pieces", |rig| used(rig) >= 300_000);
    // Sixel data beside it: the other one goes.
    rig.feed(&client, slow, format!("\x1bPq{}", "~".repeat(200_000)));
    rig.until("the sixel data", |rig| (200_000..250_000).contains(&used(rig)));
    let (pause, mut waited) = (TRANSFER_TIMEOUT * 4 / 5, Duration::ZERO);
    while used(&rig) >= 200_000 {
        assert!(waited < TRANSFER_LIMIT, "still there after {waited:?}");
        rig.feed(&client, slow, "~");
        rig.pass(pause);
        rig.turn();
        waited += pause;
    }
    assert!(waited > TRANSFER_LIMIT * 3 / 4, "given up after {waited:?} already");
    assert_eq!(rig.daemon.sessions[&slow].transfer_deadline(), None, "no timer at rest");
    // The time is that of one image: a program may begin another one for as long as it wants.
    rig.feed(&client, slow, "\x1b\\");
    rig.until("the sixel image", |rig| !rig.daemon.sessions[&slow].pictures.is_busy());
    let mut waited = Duration::ZERO;
    while waited < TRANSFER_LIMIT * 2 {
        rig.feed(&client, slow, "\x1b_Ga=T,i=1,s=9,v=9,m=1;AAAA\x1b\\");
        rig.pass(pause);
        rig.turn();
        assert!(rig.daemon.sessions[&slow].transfer_deadline().is_some(), "after {waited:?}");
        waited += pause;
    }
}

/// What images ask of the parser with a few bytes is done in parts: the other sessions get their
/// turn between them (FR-SESS-009).
#[test]
fn a_flood_of_images_gives_way_after_a_share_of_work() {
    let mut rig = Rig::new();
    let (mut client, busy) = rig.viewer();
    let other = rig.session(&mut client);
    rig.feed(&client, busy, "\x1b_Ga=t,i=1,q=2,s=1,v=1;AAAA/w==\x1b\\");
    let flood = "\x1b_Ga=p,i=1,q=2,r=9999\x1b\\".repeat(2_000);
    let bytes = Bytes::new(flood.into_bytes());
    rig.send(&client, &ClientMessage::Input { session_id: busy, bytes });
    let lines = |rig: &Rig| {
        let term = rig.daemon.sessions[&busy].term.as_deref();
        term.map_or(0, |term| term.scrollback().pushed_lines())
    };
    let (mut before, mut most, mut turns) = (0, 0, 0);
    while turns < 100 {
        rig.turn();
        let now = lines(&rig);
        (most, turns) = (most.max(now - before), if now > 0 { turns + 1 } else { 0 });
        before = now;
    }
    let share = ferrum_vt::MAX_IMAGE_WORK as u64;
    assert!(most <= share + 1_000, "{most} lines in one turn");
    assert!(before < 2_000 * 400, "it is still at it");
    rig.print(&client, other, "other", "other");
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
    rig.daemon.resize_image_room();
    let (mut client, id) = rig.viewer();
    rig.print(&client, id, &format!("{}none", sixel(2, 2)), "none");
    assert_eq!((rig.held(id), client.images()), (0, None));
}

/// The settings an import brings hold for the sessions that run: a smaller cache, or none.
#[test]
fn imported_settings_free_the_images_over_them() {
    let mut rig = Rig::new();
    let (mut client, first) = rig.viewer();
    let second = rig.session(&mut client);
    rig.print(&client, first, &format!("{}one", sixel(30, 10)), "one");
    rig.print(&client, second, &format!("{}two", sixel(30, 10)), "two");
    let (one, two) = (rig.held(first), rig.held(second));
    assert!(one > 0 && two > 0);
    // Room for one picture and the records of both sessions.
    rig.daemon.image_room.set_limit(two + 50_000);
    rig.turn();
    assert_eq!((rig.held(first), rig.held(second)), (0, two), "the oldest one went");
    let shown =
        |rig: &Rig, id| rig.daemon.sessions[&id].term.as_deref().unwrap().image_placements().len();
    assert_eq!((shown(&rig, first), shown(&rig, second)), (0, 1));
    transfers::stage_project(&rig.dir, 7, "bash");
    let mut settings = Settings::default();
    settings.terminal.images = false;
    settings.save(&rig.dir.join("settings.toml")).unwrap();
    let mode = ImportMode::Merge;
    rig.send(&client, &ClientMessage::ImportProjects { request: 1, transfer: 7, mode });
    let is_answer = |m: &DaemonMessage| matches!(m, DaemonMessage::Transferred { .. });
    let _answer = rig.wait(&mut client, "the import", is_answer);
    assert!(!rig.daemon.config.settings.terminal.images);
    assert_eq!((rig.held(second), rig.daemon.image_room.used()), (0, 0));
    assert_eq!(shown(&rig, second), 0);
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
    assert!(left.is_unused() && !left.is_busy());
}
