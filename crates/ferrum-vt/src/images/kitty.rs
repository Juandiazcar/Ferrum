//! The kitty graphics protocol, the subset of FR-TERM-012: images sent in the escape code itself as
//! PNG, RGB or RGBA, shown, and deleted. Specification:
//! <https://sw.kovidgoyal.net/kitty/graphics-protocol/>.
//!
//! What is not in the subset is answered as an error, which is how the protocol lets a program find
//! out: files and shared memory (`t=f`, `t`, `s`: a program must not make Ferrum read files,
//! `docs/10` §3), animation, Unicode placeholders and relative placements. The answers are fixed
//! text and the ids the program sent, as numbers (`docs/10` §3 item 3).

use base64::Engine as _;
use base64::engine::general_purpose::GeneralPurpose;
use base64::engine::{DecodePaddingMode, GeneralPurposeConfig};

use super::in_proportion;
use super::show::{Motion, Spot};
use crate::core::Core;
use crate::events::EventSink;
use crate::image::{
    Action, Command, Ground, Hold, ImageError, ImageSource, Images, Packing, Picture, Placement,
    RawFormat, Request, Transfer, TransferState,
};
use crate::limits::{MAX_IMAGE_BYTES, MAX_IMAGE_SIDE};
use crate::reply::{Reply, ST};

mod delete;

/// Base64 with or without its padding: the protocol asks for it, not every program sends it.
pub(super) const BASE64: GeneralPurpose = GeneralPurpose::new(
    &base64::alphabet::STANDARD,
    GeneralPurposeConfig::new().with_decode_padding_mode(DecodePaddingMode::Indifferent),
);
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
type Problem = &'static [u8];

const NO_IMAGE: Problem = b"ENOENT:Put command refers to non-existent image";
const TWO_NAMES: Problem = b"EINVAL:Must not specify both image id and image number";
/// kitty's own answer for a file it cannot read: it does not say whether there is one.
const NOT_DIRECT: Problem = b"EBADF:Failed to read image file";
const BAD_FORMAT: Problem = b"EINVAL:Unknown image format";
const BAD_PACKING: Problem = b"EINVAL:Unknown image compression";
const BAD_BASE64: Problem = b"EINVAL:Failed to parse the image payload as base64";
const TOO_MUCH: Problem = b"EFBIG:Too much data";
const TOO_LARGE: Problem = b"EINVAL:Image too large";
const TOO_SHORT: Problem = b"ENODATA:Insufficient image data";
const BAD_DATA: Problem = b"EBADMSG:Failed to decode the image";
const ABANDONED: Problem = b"ETIMEDOUT:Decoding the image took too long";
const UNSUPPORTED: Problem = b"EINVAL:Not supported by this terminal";
const EMPTY_SOURCE: Problem = b"EINVAL:The source rectangle is outside the image";

/// How an image is laid out: the columns and rows it takes when they are given, its offset in its
/// first cell and its size, in pixels.
type Shape = (Option<(u16, u16)>, (u16, u16), (u32, u32));

fn problem_of(error: ImageError) -> Problem {
    match error {
        ImageError::Invalid => BAD_DATA,
        ImageError::TooLarge => TOO_LARGE,
        ImageError::Truncated => TOO_SHORT,
        ImageError::Abandoned => ABANDONED,
    }
}

/// Whether a command that carries an image can be served, before any of it is kept.
fn check(command: &Command) -> Result<(), Problem> {
    if command.number(b'i') != 0 && command.number(b'I') != 0 {
        return Err(TWO_NAMES);
    }
    if !matches!(command.letter(b't'), 0 | b'd') {
        return Err(NOT_DIRECT);
    }
    if !matches!(command.letter(b'o'), 0 | b'z') {
        return Err(BAD_PACKING);
    }
    if !matches!(command.number(b'f'), 0 | FORMAT_RGB | FORMAT_RGBA | FORMAT_PNG) {
        return Err(BAD_FORMAT);
    }
    check_placement(command)
}

/// Unicode placeholders (`U`) and relative placements (`P`, `Q`) are not in the subset.
fn check_placement(command: &Command) -> Result<(), Problem> {
    let is_plain = b"UPQ".iter().all(|&key| command.number(key) == 0);
    if is_plain { Ok(()) } else { Err(UNSUPPORTED) }
}

fn source_of(command: &Command, bytes: Vec<u8>) -> ImageSource {
    let packing = if command.letter(b'o') == 0 { Packing::Plain } else { Packing::Zlib };
    let format = match command.number(b'f') {
        FORMAT_PNG => return ImageSource::Png { packing, bytes },
        FORMAT_RGB => RawFormat::Rgb,
        _ => RawFormat::Rgba,
    };
    let size = (command.number(b's'), command.number(b'v'));
    ImageSource::Raw { format, size, packing, bytes }
}

impl<S: EventSink> Core<S> {
    /// One command: `G`, the control data and, after a `;`, the payload.
    pub(crate) fn kitty_graphics(&mut self, string: &[u8]) {
        let Some(string) = string.strip_prefix(b"G").filter(|_| self.image_room > 0) else {
            return;
        };
        let end = memchr::memchr(b';', string).unwrap_or(string.len());
        let control = string.get(..end).unwrap_or_default();
        let payload = string.get(end + 1..).unwrap_or_default();
        let Some(command) = Command::parse(control) else { return };
        let open = self.images.as_deref_mut().and_then(|images| images.transfer.take());
        if let Some(transfer) = open.filter(|_| command.is_part()) {
            return self.kitty_receive(transfer, &command, payload);
        }
        match command.action() {
            Action::Transmit | Action::TransmitAndShow | Action::Query => {
                let mut state = TransferState::Good;
                if let Err(problem) = check(&command) {
                    self.answer(&command, 0, Err(problem));
                    state = TransferState::Refused;
                }
                let transfer = Transfer { command: command.clone(), bytes: Vec::new(), state };
                self.kitty_receive(transfer, &command, payload);
            }
            Action::Show => {
                let (id, number) = (command.number(b'i'), command.number(b'I'));
                let named = |images: &Images| images.by_name(id, number).copied();
                let image = self.images.as_deref().and_then(named);
                let result = match image {
                    _ if id != 0 && number != 0 => Err(TWO_NAMES),
                    Some(image) => self.kitty_show(image.key, &command),
                    None => Err(NO_IMAGE),
                };
                self.answer(&command, image.map_or(0, |image| image.id), result);
            }
            Action::Delete => self.kitty_delete(&command),
            Action::Unsupported => self.answer(&command, 0, Err(UNSUPPORTED)),
        }
    }

    /// Adds the payload of `part` to an image, and hands it to the decoder when it is whole.
    fn kitty_receive(&mut self, mut transfer: Transfer, part: &Command, payload: &[u8]) {
        if transfer.state == TransferState::Good
            && let Err(problem) = append(&mut transfer.bytes, payload)
        {
            transfer.bytes = Vec::new();
            transfer.state = TransferState::Refused;
            self.answer(&transfer.command, 0, Err(problem));
        }
        if part.has_more() {
            self.images.get_or_insert_default().transfer = Some(transfer);
        } else if transfer.state == TransferState::Good {
            let command = transfer.command.finished_by(part);
            let source = source_of(&command, transfer.bytes);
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
                images.remove(old);
            }
        }
        let key = self.add_image(&picture, (id, number));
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
        let size = image.map(|image| image.size).ok_or(NO_IMAGE)?;
        let cut = |from: u32, length: u32, side: u32| {
            let rest = side.saturating_sub(from);
            if length == 0 { rest } else { rest.min(length) }
        };
        let (x, y) = (command.number(b'x'), command.number(b'y'));
        let width = cut(x, command.number(b'w'), size.0);
        let height = cut(y, command.number(b'h'), size.1);
        if width == 0 || height == 0 {
            return Err(EMPTY_SOURCE);
        }
        let id = command.number(b'p');
        if let Some(images) = self.images.as_deref_mut().filter(|_| id != 0) {
            // The same image and placement id: it moves there.
            let is_other = |placement: &Placement| (placement.image, placement.id) != (key, id);
            images.primary.retain(is_other);
            images.alt.retain(is_other);
        }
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
        let count = |key| command.number(key).min(MAX_IMAGE_SIDE);
        let (cols, rows) = (count(b'c'), count(b'r'));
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
    fn answer(&mut self, command: &Command, id: u32, result: Result<(), Problem>) {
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
        self.send(&reply.text(b";").text(result.err().unwrap_or(b"OK")).text(ST));
    }
}

/// Decodes a base64 payload to the end of `bytes`.
fn append(bytes: &mut Vec<u8>, payload: &[u8]) -> Result<(), Problem> {
    if bytes.len().saturating_add(base64::decoded_len_estimate(payload.len())) > MAX_IMAGE_BYTES {
        return Err(TOO_MUCH);
    }
    BASE64.decode_vec(payload, bytes).map_err(|_| BAD_BASE64)
}
