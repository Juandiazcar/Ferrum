//! Getting the images of the panes (protocol 1.6): the daemon learns how large the cells are, says
//! where images go, and sends their pixels a piece at a time, each when it is asked for: one
//! request is under way in the window, and only its answer is taken, so images never pile up before the text.

use ferrum_proto::{ClientMessage, DaemonMessage, IMAGES_MINOR, SessionId};
use ferrum_render::font::CellMetrics;

use super::Panes;
use crate::action::Action;
use crate::terminal::images::{Piece, Progress};

/// What the panes know of images.
#[derive(Debug, Default)]
pub(super) struct ImagePull {
    /// Most bytes that images take in the windows together, their places included; 0: images are
    /// off.
    room: usize,
    /// How many windows share it, those that show images; 0 is one.
    windows: usize,
    /// The cell size the daemon was told.
    told: Option<(u16, u16)>,
    /// The piece asked for and not here yet: session, image and offset.
    asked: Option<(SessionId, u32, u32)>,
    /// Bytes the panes held at the last look.
    taken: usize,
}

impl ImagePull {
    /// A new connection: nothing was told or asked yet.
    pub(super) fn restart(&mut self) {
        (self.told, self.asked) = (None, None);
    }

    /// The window's part of the room.
    fn share(&self) -> usize {
        self.room / self.windows.max(1)
    }
}

impl Panes {
    /// The panes share the room for images with those of all `windows`, from now on: with less of
    /// it the lowest images go, with more those refused before are asked for again.
    pub(crate) fn share_images(&mut self, windows: usize, out: &mut Vec<Action>) {
        let before = self.images.share();
        self.images.windows = windows;
        let mut room = self.images.share();
        if room == before {
            return;
        }
        if room > before {
            self.images.taken = usize::MAX; // as if images went
        } else {
            // The places of every pane stay first: the daemon sends them once.
            let mut places = self.list.iter().map(|pane| pane.view.images.places()).sum::<usize>();
            for pane in &mut self.list {
                places = places.saturating_sub(pane.view.images.places());
                pane.view.images.keep_within(room.saturating_sub(places));
                room = room.saturating_sub(pane.view.images.bytes());
            }
            self.images.taken = self.image_bytes(); // no one gets another chance for what went
        }
        self.ask_for_pixels(out);
    }

    /// Whether a pane shows images, or waits for their pixels.
    pub(crate) fn has_images(&self) -> bool {
        self.image_bytes() > 0
    }

    /// Holds images within the UI's half of `performance.image_cache_mib` (the daemon has the
    /// other one, `docs/03` §2); none when `terminal.images` is off.
    pub(crate) fn with_images(mut self, settings: &ferrum_config::Settings) -> Self {
        self.set_image_room(settings);
        self
    }

    /// See [`Self::with_images`].
    pub(super) fn set_image_room(&mut self, settings: &ferrum_config::Settings) {
        let cache = u64::from(settings.performance.image_cache_mib.get()) << 20;
        let room = if settings.terminal.images { cache / 2 } else { 0 };
        self.images.room = usize::try_from(room).unwrap_or(usize::MAX);
    }

    /// Tells the daemon the size of the cells when it is another one: from the first time on, it
    /// takes images from programs.
    pub(super) fn tell_cells(&mut self, metrics: CellMetrics, out: &mut Vec<Action>) {
        if self.images.room == 0 || self.minor.is_none_or(|minor| minor < IMAGES_MINOR) {
            return;
        }
        let side = |length| u16::try_from(length).unwrap_or(u16::MAX);
        let (width, height) = (side(metrics.width), side(metrics.height));
        if self.images.told.replace((width, height)) != Some((width, height)) {
            out.push(Action::Images(ClientMessage::CellSize { width, height }));
        }
    }

    /// Takes the messages about images; `None` for the others, else whether a frame is needed.
    /// Placements need none: the rows they belong to follow.
    pub(super) fn image_message(
        &mut self,
        message: &DaemonMessage,
        out: &mut Vec<Action>,
    ) -> Option<bool> {
        let mut progress = Progress::Incomplete;
        match message {
            DaemonMessage::Images { session_id, numbering, placements } => {
                let free = self.images.share().saturating_sub(self.image_bytes());
                let view = self.view_mut(*session_id)?;
                let room = free.saturating_add(view.images.bytes());
                view.images.place(*numbering, placements.as_slice(), room);
            }
            DaemonMessage::ImageData { session_id, image, size, original, offset, bytes } => {
                let asked = (*session_id, *image, *offset);
                if self.images.asked.take_if(|waiting| *waiting == asked).is_none() {
                    return Some(false); // of a request that is over: the one under way goes on
                }
                let (size, original) = (*size, *original);
                let bytes = bytes.as_slice();
                let piece = Piece { image: *image, size, original, offset: *offset, bytes };
                progress = self.add_piece(*session_id, piece);
            }
            _ => return None,
        }
        self.ask_for_pixels(out);
        Some(progress == Progress::Complete)
    }

    fn add_piece(&mut self, session: SessionId, piece: Piece<'_>) -> Progress {
        let room = self.images.share().saturating_sub(self.image_bytes());
        let view = self.view_mut(session); // `None`: the pane went away
        view.map_or(Progress::Incomplete, |view| view.images.add(piece, room))
    }

    fn image_bytes(&self) -> usize {
        self.list.iter().map(|pane| pane.view.images.bytes()).sum()
    }

    /// Asks for the next piece. When images went, whichever pane they were of, those refused for
    /// lack of room have another chance.
    pub(super) fn ask_for_pixels(&mut self, out: &mut Vec<Action>) {
        let taken = self.image_bytes();
        if taken < std::mem::replace(&mut self.images.taken, taken) {
            self.list.iter_mut().for_each(|pane| pane.view.images.ask_again());
        }
        if self.images.asked.is_some() || self.images.room == 0 {
            return;
        }
        let wanted = self.list.iter().find_map(|pane| {
            let (image, offset) = pane.view.images.wanted()?;
            Some((pane.session, image, offset))
        });
        self.images.asked = wanted;
        if let Some((session_id, image, offset)) = wanted {
            out.push(Action::Images(ClientMessage::GetImage { session_id, image, offset }));
        }
    }
}

#[cfg(test)]
mod tests;
