//! Images on the screen (FR-TERM-012, 013, 009): where a decoded image goes, and what happens to
//! it when the text moves. The pixels are the business of the terminal's owner, which decodes them
//! ([`Terminal::take_image_job`]) and keeps them under the number of the image.
//!
//! An image is anchored to the number of a line (`Terminal::screen_line`), so scrolling the whole
//! screen into the history moves nothing here. Nothing is allocated before the first image.

use crate::core::{Core, Pause};
use crate::events::EventSink;
use crate::image::{
    Hold, Image, ImageError, ImageJob, ImageRoom, ImageSource, Images, NoRoom, Page, Pending,
    Picture, Placement, Request, Scrolled,
};
use crate::limits::{MAX_IMAGE_SIDE, MAX_IMAGE_WORK};
use crate::terminal::Terminal;

mod iterm;
mod kitty;
mod receive;
mod reflow;
mod show;

pub(crate) use iterm::InlineImage;
use kitty::Problem;
pub(crate) use receive::Transfer;
pub(crate) use reflow::{Anchors, cut_image};

/// Images and placements a command looks at for the work of moving one row ([`Core::charge`]).
const RECORDS_PER_UNIT: usize = 16;

/// How many rows of a region scrolled, and which way.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Rows {
    Up(usize),
    Down(usize),
}

fn signed(value: usize) -> i64 {
    i64::try_from(value).unwrap_or(i64::MAX)
}

fn line_number(value: u64) -> i64 {
    i64::try_from(value).unwrap_or(i64::MAX)
}

/// `length` of a side scaled as the other one was, `from` to `to`.
fn in_proportion(length: u32, from: u32, to: u32) -> u32 {
    let scaled = u64::from(length) * u64::from(to) / u64::from(from.max(1));
    u32::try_from(scaled).unwrap_or(MAX_IMAGE_SIDE).clamp(1, MAX_IMAGE_SIDE)
}

impl<S: EventSink> Core<S> {
    fn page(&self) -> Page {
        if self.alt_active() { Page::Alternate } else { Page::Primary }
    }

    /// The number of the first line of the shown screen, as the images count: the rows that a
    /// repaint holds back from the history (`repaint.rs`) get the numbers they have in it later.
    // shortcut: until that repaint ends, an image shows that many rows too low; tell the owner the
    // held rows if a PTY ever takes longer over it than a frame.
    pub(crate) fn first_line(&self) -> u64 {
        let pushed = self.scrollback.pushed_lines();
        if self.alt_active() { pushed } else { pushed.saturating_add(self.held_rows()) }
    }

    /// Counts a change of the images.
    fn images_changed(&mut self) {
        self.image_serial = self.image_serial.wrapping_add(1).max(1);
    }

    /// Whether the owner of the terminal shows images.
    pub(crate) fn shows_images(&self) -> bool {
        self.image_room.limit() > 0
    }

    /// Counts work done for images, a unit being about the work of a line feed. A command of a few
    /// bytes can ask for a lot of it: past [`MAX_IMAGE_WORK`] the step ends, so that other sessions
    /// get their turn.
    pub(super) fn charge(&mut self, units: usize) {
        self.image_work = self.image_work.saturating_add(units).saturating_add(1);
        if self.image_work > MAX_IMAGE_WORK && self.pause.is_none() {
            self.pause = Some(Pause::Work);
        }
    }

    /// Moves the placements with the rows that scrolled since they were last looked at.
    pub(crate) fn settle_images(&mut self) {
        let Some(images) = self.images.as_deref_mut().filter(|images| !images.is_settled()) else {
            return;
        };
        let (has_moved, count) = (images.settle(), images.count());
        self.charge_records(count);
        if has_moved {
            self.images_changed();
        }
    }

    /// The images, which exist from now on.
    fn started_images(&mut self) -> Result<&mut Images, NoRoom> {
        if self.images.is_none() {
            self.images = Some(Box::new(Images::new(&self.image_room)?));
        }
        self.images.as_deref_mut().ok_or(NoRoom)
    }

    /// The images, with every placement where its row is.
    fn settled_images(&mut self) -> Option<&mut Images> {
        self.settle_images();
        self.images.as_deref_mut()
    }

    /// Counts the work of going through `count` images and placements.
    fn charge_records(&mut self, count: usize) {
        self.charge(count / RECORDS_PER_UNIT);
    }

    /// Hands an image to the owner of the terminal, who decodes it before the next byte is parsed.
    /// The space for its records is made now: the picture may take all that is left of the room.
    pub(crate) fn request_image(&mut self, request: Request, source: ImageSource) {
        let (page, room) = (self.page(), self.image_room.clone());
        let images = self.started_images();
        match images.and_then(|images| images.make_room(page).map(|()| images)) {
            Ok(images) => {
                images.pending = Some(Pending::new(request, source, &room));
                self.pause = Some(Pause::Image);
            }
            Err(NoRoom) => {
                let _nothing = self.image_ready(request, Err(ImageError::NoRoom));
            }
        }
    }

    /// Rows `top..=bottom` of the shown screen scrolled; `before` was the number of its first line.
    pub(crate) fn images_scrolled(&mut self, region: (usize, usize), rows: Rows, before: u64) {
        let page = self.page();
        let last = self.screen().grid.lines().saturating_sub(1);
        let after = self.first_line();
        let Some(images) = self.images.as_deref_mut() else { return };
        let (top, bottom) = region;
        let by = match rows {
            Rows::Up(rows) => -signed(rows),
            Rows::Down(rows) => signed(rows),
        };
        let pushed = line_number(after) - line_number(before);
        if images.shown(page).is_empty() || (region == (0, last) && pushed == -by) {
            return; // the numbers of the lines did not change
        }
        let scrolled = Scrolled {
            top: signed(top),
            bottom: signed(bottom),
            by,
            before: line_number(before),
            after: line_number(after),
            into_history: page == Page::Primary && top == 0 && by < 0,
        };
        if let Some(has_moved) = images.scroll(page, scrolled) {
            let count = images.count();
            self.charge_records(count);
            if has_moved {
                self.images_changed();
            }
        }
    }

    /// ED 2: the images on the screen are cleared with it (kitty graphics protocol, *Interaction
    /// with other terminal actions*). One that hangs on cells keeps the part in the history.
    pub(crate) fn clear_images(&mut self) {
        let page = self.page();
        let first = self.first_line();
        let Some(images) = self.settled_images() else { return };
        let mut is_cut = false;
        let is_less = images.retain(page, |placement| {
            if placement.hold == Hold::Cells && (placement.line..placement.end()).contains(&first) {
                let kept = u16::try_from(first - placement.line).unwrap_or(u16::MAX);
                is_cut |= kept > 0;
                placement.rows = kept;
            }
            placement.rows > 0 && placement.end() <= first
        });
        let count = images.count();
        self.charge_records(count);
        if is_less || is_cut {
            self.images_changed();
        }
    }

    /// Forgets the images of lines the history dropped, and the ones nothing shows any more.
    pub(crate) fn sweep_images(&mut self) {
        let first = self.scrollback.dropped_lines();
        let Some(images) = self.settled_images() else { return };
        let count = |images: &Images| (images.primary.len(), images.list.len());
        let before = count(images);
        images.forget_before(first);
        images.sweep();
        let (is_changed, left) = (before != count(images), images.count());
        if images.is_empty() {
            self.images = None;
        }
        self.charge_records(left);
        if is_changed {
            self.images_changed();
        }
    }

    /// RIS.
    pub(crate) fn drop_images(&mut self) {
        if self.images.take().is_some() {
            self.images_changed();
        }
    }

    /// The alternate screen is gone, with its images.
    pub(crate) fn leave_alt_images(&mut self) {
        if let Some(images) = self.settled_images()
            && images.retain(Page::Alternate, |_| false)
        {
            self.images_changed();
        }
    }

    /// The rows of the alternate screen have new numbers; the first one's was `before`.
    pub(crate) fn move_alt_images(&mut self, before: u64) {
        let by = line_number(self.scrollback.pushed_lines()) - line_number(before);
        if let Some(images) = self.settled_images().filter(|images| !images.alt.is_empty()) {
            for placement in images.alt.iter_mut() {
                placement.line = placement.line.saturating_add_signed(by);
            }
            self.images_changed();
        }
    }

    /// What the decoder made of the image being waited for.
    fn image_decoded(&mut self, result: Result<Picture, ImageError>) -> Option<(u32, Picture)> {
        let pending = self.images.as_deref_mut()?.pending.take()?;
        let shown = self.image_ready(pending.request, result);
        self.sweep_images();
        shown.filter(|(key, _)| self.has_image(*key))
    }

    /// Shows the image of `request`, or says why it is not shown.
    fn image_ready(
        &mut self,
        request: Request,
        result: Result<Picture, ImageError>,
    ) -> Option<(u32, Picture)> {
        match (request, result) {
            (Request::Kitty(command), result) => self.kitty_decoded(&command, result),
            (Request::Sixel(ground), Ok(picture)) => self.show_sixel(ground, picture),
            (Request::Inline(image), Ok(picture)) => self.show_inline(image, picture),
            (Request::Sixel(_) | Request::Inline(_), Err(error)) => {
                // Their protocols have no answer.
                tracing::debug!(%error, "image not shown");
                None
            }
        }
    }

    /// Keeps the image of `picture` under a new key.
    fn add_image(&mut self, picture: &Picture, (id, number): (u32, u32)) -> Result<u32, NoRoom> {
        self.images_changed();
        self.image_keys = self.image_keys.wrapping_add(1).max(1);
        let key = self.image_keys;
        let image = Image { key, id, number, size: picture.original, shown: picture.shown };
        self.started_images()?.add(image)?;
        Ok(key)
    }

    fn has_image(&self, key: u32) -> bool {
        self.images.as_deref().is_some_and(|images| images.by_key(key).is_some())
    }
}

impl<S: EventSink> Terminal<S> {
    /// The memory the images take, from their first byte on. Without any, the default, images are
    /// off: their sequences are ignored, and none is announced.
    pub fn set_image_room(&mut self, room: &ImageRoom) {
        self.core.image_room = room.clone();
    }

    /// Width and height of a cell in pixels, as the client shows it. Images placed from now on
    /// take their cells by it.
    pub fn set_cell_size(&mut self, (width, height): (u16, u16)) {
        self.core.cell_size = (width.max(1), height.max(1));
    }

    /// The image [`Pause::Image`] is about. The result goes to
    /// [`image_decoded`](Self::image_decoded).
    pub fn take_image_job(&mut self) -> Option<ImageJob> {
        self.core.images.as_deref_mut()?.pending.as_mut()?.job.take()
    }

    /// Shows the image a job decoded and answers the program. The owner keeps the picture returned,
    /// under its number, while [`has_image`](Self::has_image) says so.
    pub fn image_decoded(&mut self, result: Result<Picture, ImageError>) -> Option<(u32, Picture)> {
        self.core.image_decoded(result)
    }

    /// Decodes the image being waited for here and now.
    pub(crate) fn decode_image(&mut self) {
        if let Some(job) = self.take_image_job() {
            let _pixels = self.image_decoded(job.run());
        }
    }

    /// Changes whenever an image or a place of one does; 0 while there never was an image.
    pub fn image_version(&self) -> u32 {
        self.core.image_serial
    }

    /// The images on the shown screen and, on the primary one, its history, in drawing order.
    pub fn image_placements(&self) -> &[Placement] {
        let page = self.core.page();
        self.core.images.as_deref().map_or(&[], |images| match page {
            Page::Primary => &images.primary,
            Page::Alternate => &images.alt,
        })
    }

    /// Whether the terminal may still show image `key`.
    pub fn has_image(&self, key: u32) -> bool {
        self.core.has_image(key)
    }

    /// Forgets the images of lines that left the history, and those whose pixels are gone (`keep`
    /// refuses their number): they are no longer shown, nor known to the program.
    pub fn retain_images(&mut self, keep: impl Fn(u32) -> bool) {
        let Some(images) = self.core.settled_images() else { return };
        let gone = images.list.iter().map(|image| image.key).filter(|&key| !keep(key));
        let mut gone: Vec<u32> = gone.collect();
        if !gone.is_empty() {
            gone.sort_unstable();
            images.remove(|key| gone.binary_search(&key).is_ok());
            self.core.images_changed();
        }
        self.core.sweep_images();
    }
}
