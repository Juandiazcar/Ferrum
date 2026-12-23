//! The kitty graphics protocol, the subset of FR-TERM-012: images sent in the escape code itself as
//! PNG, RGB or RGBA, shown, and deleted. Specification:
//! <https://sw.kovidgoyal.net/kitty/graphics-protocol/>.
//!
//! What is not in the subset is answered as an error, which is how the protocol lets a program find
//! out: files and shared memory (`t=f`, `t`, `s`: a program must not make Ferrum read files,
//! `docs/10` §3), animation, Unicode placeholders and relative placements. The answers are fixed
//! text and the ids the program sent, as numbers (`docs/10` §3 item 3).

use super::receive::{Transfer, TransferState};
use super::show::{Motion, Spot};
use crate::core::Core;
use crate::events::EventSink;
use crate::image::{
    Action, Ground, Hold, ImageBytes, ImageError, ImageSource, Images, NoRoom, Packing, Picture,
    Placement, RawFormat, Request,
};
use crate::limits::MAX_IMAGE_SIDE;
use crate::reply::{Reply, ST};

mod delete;

pub(crate) use crate::image::Command;

/// `ESC _ G`: the start of an answer.
const ANSWER: &[u8] = b"\x1b_G";
/// Values of `f`: the format of the pixels. 0 is the default, RGBA.
const FORMAT_RGB: u32 = 24;
const FORMAT_RGBA: u32 = 32;
const FORMAT_PNG: u32 = 100;
/// Values of `q`: errors only, and no answer at all.
const ERRORS_ONLY: u32 = 1;
const SILENT: u32 = 2;

/// What is wrong with a command, as the answer says it: a code of the C library, a colon and a
/// text.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Problem(&'static str);

impl Problem {
    const NO_IMAGE: Self = Self("ENOENT:Put command refers to non-existent image");
    const TWO_NAMES: Self = Self("EINVAL:Must not specify both image id and image number");
    /// kitty's own answer for a file it cannot read: it does not say whether there is one.
    const NOT_DIRECT: Self = Self("EBADF:Failed to read image file");
    const BAD_FORMAT: Self = Self("EINVAL:Unknown image format");
    const BAD_PACKING: Self = Self("EINVAL:Unknown image compression");
    pub(super) const BAD_BASE64: Self = Self("EINVAL:Failed to parse the image payload as base64");
    pub(super) const TOO_MUCH: Self = Self("EFBIG:Too much data");
    const NOT_SENT: Self = Self("ETIMEDOUT:The image was not sent to its end");
    const TOO_LARGE: Self = Self("EINVAL:Image too large");
    const TOO_SHORT: Self = Self("ENODATA:Insufficient image data");
    const BAD_DATA: Self = Self("EBADMSG:Failed to decode the image");
    const ABANDONED: Self = Self("ETIMEDOUT:Decoding the image took too long");
    const UNSUPPORTED: Self = Self("EINVAL:Not supported by this terminal");
    const EMPTY_SOURCE: Self = Self("EINVAL:The source rectangle is outside the image");

    /// The text of the answer.
    pub(super) fn text(self) -> &'static str {
        self.0
    }
}

/// How an image is laid out: the columns and rows it takes when they are given, its offset in its
/// first cell and its size, in pixels.
type Shape = (Option<(u16, u16)>, (u16, u16), (u32, u32));

fn problem_of(error: ImageError) -> Problem {
    match error {
        ImageError::Invalid => Problem::BAD_DATA,
        ImageError::TooLarge => Problem::TOO_LARGE,
        ImageError::Truncated => Problem::TOO_SHORT,
        ImageError::NoRoom => Problem::TOO_MUCH,
        ImageError::Abandoned => Problem::ABANDONED,
    }
}

/// Whether a command that carries an image can be served, before any of it is kept.
fn check(command: &Command) -> Result<(), Problem> {
    if command.number(b'i') != 0 && command.number(b'I') != 0 {
        return Err(Problem::TWO_NAMES);
    }
    if !matches!(command.letter(b't'), 0 | b'd') {
        return Err(Problem::NOT_DIRECT);
    }
    if !matches!(command.letter(b'o'), 0 | b'z') {
        return Err(Problem::BAD_PACKING);
    }
    if !matches!(command.number(b'f'), 0 | FORMAT_RGB | FORMAT_RGBA | FORMAT_PNG) {
        return Err(Problem::BAD_FORMAT);
    }
    check_placement(command)
}

/// Unicode placeholders (`U`) and relative placements (`P`, `Q`) are not in the subset.
fn check_placement(command: &Command) -> Result<(), Problem> {
    let is_plain = b"UPQ".iter().all(|&key| command.number(key) == 0);
    if is_plain { Ok(()) } else { Err(Problem::UNSUPPORTED) }
}

fn source_of(command: &Command, bytes: ImageBytes) -> ImageSource {
    let packing = if command.letter(b'o') == 0 { Packing::Plain } else { Packing::Zlib };
    let format = match command.number(b'f') {
        FORMAT_PNG => return ImageSource::Png { packing, bytes },
        FORMAT_RGB => RawFormat::Rgb,
        _ => RawFormat::Rgba,
    };
    let size = (command.number(b's'), command.number(b'v'));
    ImageSource::Raw { format, size, packing, bytes }
}

/// `length` of a side scaled as the other one was, `from` to `to`.
fn in_proportion(length: u32, from: u32, to: u32) -> u32 {
    let scaled = u64::from(length) * u64::from(to) / u64::from(from.max(1));
    u32::try_from(scaled).unwrap_or(MAX_IMAGE_SIDE).clamp(1, MAX_IMAGE_SIDE)
}

impl<S: EventSink> Core<S> {
    /// A command starts: `control` is its control data. An image that comes with it, or a part of
    /// one, is taken from then on ([`Core::image_text`]).
    pub(crate) fn kitty_begins(&mut self, control: &[u8]) {
        let Some(command) = Command::parse(control) else { return };
        let open = self.images.as_deref_mut().and_then(|images| images.transfer.take());
        let mut result = Ok(());
        let transfer = match open.filter(|_| command.is_part()) {
            Some(open) => open,
            None if command.is_image() => {
                result = check(&command);
                self.image_starts();
                Transfer::new(Box::new(command), &self.image_room)
            }
            None => return,
        };
        if transfer.state == TransferState::Abandoned {
            result = Err(Problem::NOT_SENT);
        }
        match self.started_images() {
            Ok(images) => images.transfer = Some(transfer),
            Err(NoRoom) => return self.refuse(&transfer.command, Problem::TOO_MUCH),
        }
        if let Err(problem) = result {
            self.refuse_transfer(problem);
        }
    }

    /// The command ended, and what came with it was taken.
    pub(crate) fn kitty_ends(&mut self, control: &[u8]) {
        let Some(command) = Command::parse(control) else { return };
        let count = self.images.as_deref().map_or(0, Images::count);
        self.charge_records(count);
        match command.action() {
            Action::Transmit | Action::TransmitAndShow | Action::Query => {
                self.kitty_received(&command);
            }
            Action::Show => {
                let (id, number) = (command.number(b'i'), command.number(b'I'));
                let named = |images: &Images| images.by_name(id, number).copied();
                let image = self.images.as_deref().and_then(named);
                let result = match image {
                    _ if id != 0 && number != 0 => Err(Problem::TWO_NAMES),
                    Some(image) => self.kitty_show(image.key, &command),
                    None => Err(Problem::NO_IMAGE),
                };
                self.answer(&command, image.map_or(0, |image| image.id), result);
            }
            Action::Delete => self.kitty_delete(&command),
            Action::Unsupported => self.answer(&command, 0, Err(Problem::UNSUPPORTED)),
        }
    }

    /// `part` ended: the image goes to the decoder when it was the last one.
    fn kitty_received(&mut self, part: &Command) {
        self.image_string_ends();
        let Some(images) = self.images.as_deref_mut().filter(|_| !part.has_more()) else { return };
        if let Some(Transfer { command, state, bytes, .. }) = images.transfer.take()
            && state == TransferState::Good
        {
            let command = command.finished_by(part);
            let source = source_of(&command, bytes);
            self.request_image(Request::Kitty(Box::new(command)), source);
        }
    }

    /// The image of `command` was decoded: keeps it, shows it and answers.
    pub(super) fn kitty_decoded(
        &mut self,
        command: &Command,
        result: Result<Picture, ImageError>,
    ) -> Option<(u32, Picture)> {
        let picture = match result {
            Ok(picture) => picture,
            Err(error) => {
                self.answer(command, 0, Err(problem_of(error)));
                return None;
            }
        };
        if command.action() == Action::Query {
            self.answer(command, 0, Ok(()));
            return None;
        }
        let (mut id, number) = (command.number(b'i'), command.number(b'I'));
        if let Some(images) = self.images.as_deref_mut() {
            if number != 0 {
                id = images.free_id();
            }
            // A new image with the id of another one replaces it, placements and all.
            if let Some(old) = images.by_name(id, 0).map(|image| image.key) {
                images.remove(|key| key == old);
            }
        }
        let Ok(key) = self.add_image(&picture, (id, number)) else {
            self.answer(command, 0, Err(Problem::TOO_MUCH));
            return None;
        };
        let shown = match command.action() {
            Action::TransmitAndShow => self.kitty_show(key, command),
            _ => Ok(()),
        };
        self.answer(command, id, shown);
        Some((key, picture))
    }

    /// Places image `key` at the cursor.
    fn kitty_show(&mut self, key: u32, command: &Command) -> Result<(), Problem> {
        check_placement(command)?;
        let image = self.images.as_deref().and_then(|images| images.by_key(key));
        let size = image.map(|image| image.size).ok_or(Problem::NO_IMAGE)?;
        let cut = |from: u32, length: u32, side: u32| {
            let rest = side.saturating_sub(from);
            if length == 0 { rest } else { rest.min(length) }
        };
        let (x, y) = (command.number(b'x'), command.number(b'y'));
        let width = cut(x, command.number(b'w'), size.0);
        let height = cut(y, command.number(b'h'), size.1);
        if width == 0 || height == 0 {
            return Err(Problem::EMPTY_SOURCE);
        }
        let id = command.number(b'p');
        self.make_place(key, id).map_err(|NoRoom| Problem::TOO_MUCH)?;
        let (area, offset, shown) = self.kitty_layout(command, (width, height));
        let is_still = command.number(b'C') == 1;
        self.show(
            key,
            &Spot {
                at: None,
                offset,
                size: shown,
                area,
                source: [x, y, width, height],
                z: command.z(),
                hold: Hold::Line,
                id,
                ground: Ground::Text,
                motion: if is_still { Motion::Stay } else { Motion::After },
            },
        );
        Ok(())
    }

    /// Makes space for a placement of image `key`. The one with the same `id` goes: it moves.
    fn make_place(&mut self, key: u32, id: u32) -> Result<(), NoRoom> {
        let page = self.page();
        let images = self.settled_images().ok_or(NoRoom)?;
        if id != 0 {
            let is_other = |placement: &mut Placement| (placement.image, placement.id) != (key, id);
            images.primary.retain_mut(is_other);
            images.alt.retain_mut(is_other);
        }
        images.make_room(page)
    }

    /// The shape on the screen of an image of `source` pixels (*Controlling
    /// displayed image layout*): its own size, or, in the columns `c` or the rows `r` given, as
    /// large as fits without distortion, centered when both are.
    fn kitty_layout(&self, command: &Command, source: (u32, u32)) -> Shape {
        let cell = self.cell_size;
        let short = |value: u32| u16::try_from(value).unwrap_or(u16::MAX);
        let offset = (
            short(command.number(b'X')).min(cell.0 - 1),
            short(command.number(b'Y')).min(cell.1 - 1),
        );
        // On the screen, too, an image is not larger than the largest one.
        let count = |key, side: u16| command.number(key).min(MAX_IMAGE_SIDE / u32::from(side));
        let (cols, rows) = (count(b'c', cell.0), count(b'r', cell.1));
        let width = (cols * u32::from(cell.0)).saturating_sub(u32::from(offset.0));
        let height = (rows * u32::from(cell.1)).saturating_sub(u32::from(offset.1));
        let by_width = (width, in_proportion(source.1, source.0, width));
        let by_height = (in_proportion(source.0, source.1, height), height);
        match (cols, rows) {
            (0, 0) => (None, offset, source),
            (_, 0) => (None, offset, by_width),
            (0, _) => (None, offset, by_height),
            _ => {
                let size = if by_width.1 <= height { by_width } else { by_height };
                let margin = |room: u32, side: u32| short(room.saturating_sub(side) / 2);
                let offset = (
                    offset.0.saturating_add(margin(width, size.0)),
                    offset.1.saturating_add(margin(height, size.1)),
                );
                (Some((short(cols), short(rows))), offset, size)
            }
        }
    }

    /// Answers `command`, if it names an image and wants an answer; `id` is the one the image got.
    pub(super) fn answer(&mut self, command: &Command, id: u32, result: Result<(), Problem>) {
        let id = if id == 0 { command.number(b'i') } else { id };
        let number = command.number(b'I');
        let is_named = command.number(b'i') != 0 || number != 0;
        let is_quiet = match command.number(b'q') {
            ERRORS_ONLY => result.is_ok(),
            quiet => quiet >= SILENT,
        };
        if !is_named || is_quiet {
            return;
        }
        let mut reply = Reply::new().text(ANSWER);
        let mut separator: &[u8] = b"";
        for (key, value) in [(b"i=", id), (b"I=", number), (b"p=", command.number(b'p'))] {
            if value != 0 {
                reply = reply.text(separator).text(key).number(crate::image::index(value));
                separator = b",";
            }
        }
        self.send(
            &reply
                .text(b";")
                .text(result.map_or_else(Problem::text, |()| "OK").as_bytes())
                .text(ST),
        );
    }
}
