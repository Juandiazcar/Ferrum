//! Receiving the data of an image: base64 in one string or in several (the chunks of the kitty
//! graphics protocol, the parts of iTerm2's `MultipartFile`). It is decoded as it comes, so what is
//! held is the data itself, out of the room of the images.

use base64::Engine as _;
use base64::engine::general_purpose::GeneralPurpose;
use base64::engine::{DecodePaddingMode, GeneralPurposeConfig};

use super::kitty::Command;
use super::{InlineImage, Problem};
use crate::core::Core;
use crate::dcs::Dcs;
use crate::events::EventSink;
use crate::image::{ImageBytes, ImageRoom, NoRoom};

/// Base64 with or without its padding: the protocols ask for it, not every program sends it.
const BASE64: GeneralPurpose = GeneralPurpose::new(
    &base64::alphabet::STANDARD,
    GeneralPurposeConfig::new().with_decode_padding_mode(DecodePaddingMode::Indifferent),
);
/// Characters that stand for three bytes.
const GROUP: usize = 4;
const GROUP_BYTES: usize = 3;
/// Characters decoded at a time.
const PART: usize = 256 * GROUP;

/// What a program sends an image for.
#[derive(Debug, Clone)]
pub(crate) enum Purpose {
    /// What the first of its commands says.
    Kitty(Box<Command>),
    /// To show it at the cursor (iTerm2).
    Inline(InlineImage),
}

/// Whether an image that is being sent can still be shown.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum TransferState {
    Good,
    /// It was given up, which the program is told when it sends more.
    Abandoned,
    /// The program was told, or cannot be: the rest is dropped.
    Refused,
}

/// An image being sent.
#[derive(Debug)]
pub(crate) struct Transfer {
    pub(crate) purpose: Purpose,
    pub(crate) state: TransferState,
    pub(crate) bytes: ImageBytes,
    /// Characters of a group that is not complete.
    group: Vec<u8>,
    /// The string had its padding: nothing may follow.
    is_padded: bool,
}

impl Transfer {
    pub(super) fn new(purpose: Purpose, state: TransferState, room: &ImageRoom) -> Self {
        let bytes = ImageBytes::new(room);
        Self { purpose, state, bytes, group: Vec::with_capacity(GROUP), is_padded: false }
    }

    /// Gives the image up and its memory back.
    fn end(&mut self, state: TransferState, room: &ImageRoom) {
        (self.state, self.bytes) = (state, ImageBytes::new(room));
    }

    /// Adds base64 text that may end anywhere.
    fn add(&mut self, mut text: &[u8]) -> Result<(), Problem> {
        if !self.group.is_empty() {
            let (first, rest) = text.split_at(text.len().min(GROUP - self.group.len()));
            self.group.extend_from_slice(first);
            text = rest;
            if self.group.len() == GROUP {
                let group = std::mem::take(&mut self.group);
                self.decode(&group)?;
            }
        }
        let (whole, rest) = text.split_at(text.len() - text.len() % GROUP);
        for part in whole.chunks(PART) {
            self.decode(part)?;
        }
        self.group.extend_from_slice(rest);
        Ok(())
    }

    /// The string ended: the next one starts a new group.
    fn finish_string(&mut self) -> Result<(), Problem> {
        let rest = std::mem::take(&mut self.group);
        let result = self.decode(&rest);
        self.is_padded = false;
        result
    }

    fn decode(&mut self, text: &[u8]) -> Result<(), Problem> {
        if text.is_empty() {
            return Ok(());
        }
        let mut bytes = [0; PART / GROUP * GROUP_BYTES];
        let count = BASE64.decode_slice(text, &mut bytes).map_err(|_| Problem::BAD_BASE64)?;
        if std::mem::replace(&mut self.is_padded, text.ends_with(b"=")) {
            return Err(Problem::BAD_BASE64);
        }
        let bytes = bytes.get(..count).unwrap_or_default();
        self.bytes.push(bytes).map_err(|NoRoom| Problem::TOO_MUCH)
    }
}

impl<S: EventSink> Core<S> {
    /// Text of the image whose string is open.
    pub(crate) fn image_text(&mut self, text: &[u8]) {
        let added = match self.transfer() {
            Some(transfer) if transfer.state == TransferState::Good => transfer.add(text),
            _ => return,
        };
        self.image_received = self.image_received.wrapping_add(1);
        if let Err(problem) = added {
            self.refuse_transfer(problem);
        }
    }

    /// The string of the image ended.
    pub(crate) fn image_string_ends(&mut self) {
        let Some(transfer) = self.transfer().filter(|t| t.state == TransferState::Good) else {
            return;
        };
        if let Err(problem) = transfer.finish_string() {
            self.refuse_transfer(problem);
        }
    }

    /// The string of the image is longer than any may be: the image is lost.
    pub(crate) fn image_text_too_long(&mut self) {
        if self.transfer().is_some_and(|transfer| transfer.state == TransferState::Good) {
            self.refuse_transfer(Problem::TOO_MUCH);
        }
    }

    /// The data of an image begins to come. A session sends one at a time: the one before it is
    /// given up.
    pub(crate) fn image_starts(&mut self) {
        self.abandon_transfer();
        self.image_transfers = self.image_transfers.wrapping_add(1);
    }

    fn transfer(&mut self) -> Option<&mut Transfer> {
        self.images.as_deref_mut()?.transfer.as_mut()
    }

    /// Drops the image being sent, and tells the program when its protocol has an answer.
    pub(super) fn refuse_transfer(&mut self, problem: Problem) {
        let room = self.image_room.clone();
        let Some(transfer) = self.transfer() else { return };
        transfer.end(TransferState::Refused, &room);
        let purpose = transfer.purpose.clone();
        self.refuse(&purpose, problem);
    }

    /// Tells the program why what it sends for `purpose` is dropped.
    pub(super) fn refuse(&mut self, purpose: &Purpose, problem: Problem) {
        tracing::debug!(reason = problem.text(), "an image being sent was refused");
        if let Purpose::Kitty(command) = purpose {
            self.answer(command, 0, Err(problem));
        }
    }

    /// Gives up the image being sent: its next part never came, or came broken.
    pub(crate) fn abandon_transfer(&mut self) {
        let room = self.image_room.clone();
        if let Some(transfer) = self.transfer().filter(|t| t.state == TransferState::Good) {
            transfer.end(TransferState::Abandoned, &room);
            tracing::debug!("an image that was not sent to its end was given up");
        }
    }

    /// Which image is being sent, and a number that changes with every piece of it; `None` when
    /// there is none.
    fn image_progress(&self) -> Option<(u32, u32)> {
        let transfer = self.images.as_deref().and_then(|images| images.transfer.as_ref());
        let is_sent = transfer.is_some_and(|transfer| transfer.state == TransferState::Good);
        (is_sent || matches!(self.dcs, Dcs::Sixel { .. }))
            .then_some((self.image_transfers, self.image_received))
    }
}

impl<S: EventSink> crate::Terminal<S> {
    /// Whether an image is on its way, which takes from the room of the images: a number that every
    /// image has for its own, and one that changes with every piece of it that came. Without pieces
    /// for some time, or when all of it takes too long, the owner calls
    /// [`abandon_image`](Self::abandon_image). There is at most one image on its way.
    pub fn image_progress(&self) -> Option<(u32, u32)> {
        self.core.image_progress()
    }

    /// Gives up the image on its way and frees it.
    pub fn abandon_image(&mut self) {
        self.core.abandon_transfer();
        if matches!(self.core.dcs, Dcs::Sixel { .. }) {
            self.core.dcs = Dcs::Ignore;
        }
    }
}
