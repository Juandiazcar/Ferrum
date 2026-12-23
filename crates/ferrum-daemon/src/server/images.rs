//! Images of the sessions (FR-TERM-012, 013, 009): decoded on the worker while the output of their
//! session waits, kept within one budget for all sessions (`docs/03` §2: the image cache), and sent
//! to the clients that ask for their pixels, a piece at a time.
//!
//! Images are on once a client said how large its cells are (`CellSize`): before that nobody could
//! show one, and programs are told so. Nothing here is allocated before the first image.

use std::sync::Arc;
use std::sync::atomic::AtomicBool;

use ferrum_proto::{
    Bytes, ClientMessage, DaemonMessage, IMAGES_MINOR, ImageHold, ImagePlacement, List,
    MAX_IMAGE_PIECE_BYTES, SessionId,
};
use ferrum_pty::ResizeOutput;
use ferrum_vt::{Hold, ImageError, Picture, Placement};

use super::Daemon;
use super::lend::pty_size;
use crate::client::Client;
use crate::encode::Term;
use crate::session::guarded;
use crate::view::View;
use crate::worker::{DecodeJob, Job};

/// What a session failed while an image was placed reports (`SessionEvent::Failed`).
const FAILED_IN_IMAGE: &str = "internal error while showing an image";

const _: () = assert!(ferrum_vt::MAX_PLACEMENTS <= ferrum_proto::MAX_LIST_ITEMS);

/// Pixels a client asked for and does not have yet: the latest request.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Piece {
    session: SessionId,
    image: u32,
    offset: u32,
}

impl Daemon {
    /// The requests of protocol 1.6.
    pub(super) fn handle_images(&mut self, client: u64, message: &ClientMessage) {
        let Some(c) = self.clients.get_mut(&client).filter(|c| c.speaks(IMAGES_MINOR)) else {
            return;
        };
        match *message {
            ClientMessage::CellSize { width, height } if width > 0 && height > 0 => {
                self.resize_cells((width, height));
            }
            ClientMessage::GetImage { session_id, image, offset } => {
                c.wanted_piece = Some(Piece { session: session_id, image, offset });
            }
            _ => {}
        }
    }

    /// The cells the user sees measure `cell` pixels: every terminal answers with it, and the
    /// programs learn it from their terminal's size.
    fn resize_cells(&mut self, cell: (u16, u16)) {
        if self.cell_size.replace(cell) == Some(cell) {
            return;
        }
        self.fit_all_images();
        for session in self.sessions.values() {
            let Some(size) = session.term.as_deref().map(ferrum_vt::Terminal::size) else {
                continue;
            };
            let (Some(pty), Some(size)) = (&session.pty, pty_size(size, Some(cell))) else {
                continue;
            };
            // ConPTY has no pixels to tell, and would repaint.
            if pty.resize.output_after_resize() == ResizeOutput::Nothing
                && let Err(error) = pty.resize.resize(size)
            {
                tracing::debug!(%error, "a session's PTY was not told the size of the cells");
            }
        }
    }

    /// Tells a new terminal, or one that was lent, what the client can show.
    pub(super) fn fit_images(&self, term: &mut Term) {
        if let Some(cell) = self.cell_size {
            term.set_image_room(self.config.image_room());
            term.set_cell_size(cell);
        }
    }

    /// Does so for every terminal that is here; a lent one is told when it comes back.
    pub(super) fn fit_all_images(&mut self) {
        let Some(cell) = self.cell_size else { return };
        let room = self.config.image_room();
        for term in self.sessions.values_mut().filter_map(|session| session.term.as_deref_mut()) {
            term.set_image_room(room);
            term.set_cell_size(cell);
        }
    }

    /// Hands the image session `id` stopped at to the worker.
    pub(super) fn decode_image(&mut self, id: SessionId) {
        let Some(session) = self.sessions.get_mut(&id) else { return };
        let Some(image) = session.pictures.wanted.take() else { return };
        let cancel = session.pictures.begin();
        self.submit(Job::Decode(Box::new(DecodeJob { session: id, image, cancel })));
    }

    /// The worker finished an image.
    pub(super) fn decoded(
        &mut self,
        id: SessionId,
        result: Result<Picture, ImageError>,
        cancel: &Arc<AtomicBool>,
    ) {
        if let Some(session) = self.sessions.get_mut(&id) {
            session.pictures.finish(result, cancel);
            self.show_image(id);
        }
    }

    /// Places the image that was decoded, once the terminal is here; the session's output goes on
    /// after it.
    pub(super) fn show_image(&mut self, id: SessionId) {
        let Some(session) = self.sessions.get_mut(&id) else { return };
        let Some(term) = session.term.as_deref_mut() else { return };
        let Some(result) = session.pictures.decoded.take() else { return };
        let Some(shown) = guarded(|| term.image_decoded(result)) else {
            return self.fail_session(id, FAILED_IN_IMAGE);
        };
        if let Some((key, picture)) = shown {
            self.keep_picture(id, key, picture);
        }
        self.after_output(id);
    }

    /// Keeps the pixels of an image. Over the budget, the images used longest ago go, whichever
    /// session they are of.
    fn keep_picture(&mut self, id: SessionId, key: u32, picture: Picture) {
        self.image_uses += 1;
        let used = self.image_uses;
        if let Some(session) = self.sessions.get_mut(&id) {
            session.pictures.insert(key, picture, used);
        }
        let room = self.config.image_room();
        while self.sessions.values().map(|s| s.pictures.bytes()).sum::<usize>() > room {
            let oldest = |(id, s): (&SessionId, &crate::session::Session)| {
                s.pictures.oldest().map(|(used, key)| (used, *id, key))
            };
            let Some((_, owner, key)) = self.sessions.iter().filter_map(oldest).min() else {
                return;
            };
            if let Some(session) = self.sessions.get_mut(&owner) {
                session.pictures.retain(|held| held != key);
            }
            self.sync_images(owner);
            self.schedule_frame(owner);
        }
    }

    /// Makes the terminal and the pictures of session `id` agree: an image whose pixels are gone
    /// is no longer shown, and the pixels of one the terminal forgot are freed.
    pub(super) fn sync_images(&mut self, id: SessionId) {
        let Some(session) = self.sessions.get_mut(&id) else { return };
        let Some(term) = session.term.as_deref_mut() else { return };
        if term.image_version() == 0 && session.pictures.bytes() == 0 {
            return;
        }
        let pictures = &mut session.pictures;
        term.retain_images(|key| pictures.has(key));
        pictures.retain(|key| term.has_image(key));
    }

    /// Sends each client the piece of an image it asked for, when what it did not read yet leaves
    /// room: text goes first.
    pub(super) fn send_pieces(&mut self) {
        for client in self.clients.values_mut() {
            if client.wanted_piece.is_none() || client.is_congested() {
                continue;
            }
            let Some(Piece { session, image, offset }) = client.wanted_piece.take() else {
                continue;
            };
            self.image_uses += 1;
            let held = self.sessions.get_mut(&session);
            let held = held.and_then(|s| s.pictures.get(image, self.image_uses));
            client.send(&piece((session, image), offset, held));
        }
    }
}

/// Sends the images of a session when the client of `view` has others: before the rows that show
/// them, and nothing while there never was one.
pub(super) fn send_images(
    client: &mut Client,
    term: &Term,
    (session_id, numbering): (SessionId, u32),
    view: &mut View,
) {
    let version = term.image_version();
    let now = (version != 0).then_some((numbering, version));
    if view.images == now || !client.speaks(IMAGES_MINOR) {
        return;
    }
    view.images = now;
    view.cursor = None; // a `Damage` follows, also when no row changed: the client paints then
    let placements = term.image_placements().iter().map(placement).collect();
    let placements = List::new(placements).unwrap_or_default(); // `MAX_PLACEMENTS` fit
    client.send(&DaemonMessage::Images { session_id, numbering, placements });
}

fn placement(from: &Placement) -> ImagePlacement {
    ImagePlacement {
        image: from.image,
        line: from.line,
        col: from.col,
        cols: from.cols,
        rows: from.rows,
        skip: from.skip,
        offset: from.offset,
        size: from.size,
        cell: from.cell,
        source: from.source,
        z: from.z,
        hold: match from.hold {
            Hold::Cells => ImageHold::Cells,
            Hold::Line => ImageHold::Line,
        },
    }
}

/// The pixels of `picture` from `offset` on.
fn piece(
    (session_id, image): (SessionId, u32),
    offset: u32,
    picture: Option<&Picture>,
) -> DaemonMessage {
    let (mut size, mut original, mut bytes) = ((0, 0), (0, 0), &[][..]);
    if let Some(picture) = picture {
        size = (picture.width, picture.height);
        original = picture.original;
        let start = usize::try_from(offset).unwrap_or(usize::MAX).min(picture.pixels.len());
        let end = start.saturating_add(MAX_IMAGE_PIECE_BYTES).min(picture.pixels.len());
        bytes = picture.pixels.get(start..end).unwrap_or_default();
    }
    let bytes = Bytes::new(bytes);
    DaemonMessage::ImageData { session_id, image, size, original, offset, bytes }
}
