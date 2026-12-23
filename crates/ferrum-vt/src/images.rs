//! Images on the screen (FR-TERM-012, 013, 009): where a decoded image goes, and what happens to
//! it when the text moves. The pixels are the business of the terminal's owner, which decodes them
//! ([`Terminal::take_image_job`]) and keeps them under the number of the image.
//!
//! An image is anchored to the number of a line (`Terminal::screen_line`), so scrolling the whole
//! screen into the history moves nothing here. Nothing is allocated before the first image.

use crate::core::{Core, Pause};
use crate::events::EventSink;
use crate::image::{
    Hold, Image, ImageError, ImageJob, ImageSource, Images, Page, Pending, Picture, Placement,
    Request, Scrolled,
};
use crate::limits::MAX_IMAGE_SIDE;
use crate::terminal::Terminal;

mod iterm;
mod kitty;
mod reflow;
mod show;

pub(crate) use iterm::InlineImage;
pub(crate) use reflow::{Anchors, cut_image};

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

    /// Counts a change of the images.
    fn images_changed(&mut self) -> u32 {
        self.image_serial = self.image_serial.wrapping_add(1).max(1);
        self.image_serial
    }

    /// Hands an image to the owner of the terminal, who decodes it before the next byte is parsed.
    pub(crate) fn request_image(&mut self, request: Request, source: ImageSource) {
        let pending = Pending::new(request, source, self.image_room);
        self.images.get_or_insert_default().pending = Some(pending);
        self.pause = Some(Pause::Image);
    }

    /// Rows `top..=bottom` of the shown screen scrolled; `before` was the number of its first line.
    pub(crate) fn images_scrolled(&mut self, region: (usize, usize), rows: Rows, before: u64) {
        let page = self.page();
        let last = self.screen().grid.lines().saturating_sub(1);
        let after = self.scrollback.pushed_lines();
        let Some(images) = self.images.as_deref_mut() else { return };
        let (top, bottom) = region;
        let by = match rows {
            Rows::Up(rows) => -signed(rows),
            Rows::Down(rows) => signed(rows),
        };
        let pushed = line_number(after) - line_number(before);
        if images.page(page).is_empty() || (region == (0, last) && pushed == -by) {
            return; // the numbers of the lines did not change
        }
        images.scroll(
            page,
            &Scrolled {
                top: signed(top),
                bottom: signed(bottom),
                by,
                before: line_number(before),
                after: line_number(after),
                into_history: page == Page::Primary && top == 0 && by < 0,
            },
        );
        self.images_changed();
    }

    /// ED 2: the images on the screen are cleared with it (kitty graphics protocol, *Interaction
    /// with other terminal actions*). One that hangs on cells keeps the part in the history.
    pub(crate) fn clear_images(&mut self) {
        let page = self.page();
        let first = self.scrollback.pushed_lines();
        let Some(images) = self.images.as_deref_mut() else { return };
        images.page(page).retain_mut(|placement| {
            if placement.hold == Hold::Cells && placement.line < first {
                let kept = u16::try_from(first - placement.line).unwrap_or(u16::MAX);
                placement.rows = placement.rows.min(kept);
            }
            placement.end() <= first
        });
        self.images_changed();
    }

    /// Forgets the images of lines the history dropped, and the ones nothing shows any more.
    pub(crate) fn sweep_images(&mut self) {
        let first = self.scrollback.dropped_lines();
        let Some(images) = self.images.as_deref_mut() else { return };
        let count = |images: &Images| (images.primary.len(), images.list.len());
        let before = count(images);
        images.forget_before(first);
        images.sweep();
        let is_changed = before != count(images);
        if images.is_empty() {
            self.images = None;
        }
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
        if let Some(images) = self.images.as_deref_mut() {
            images.alt.clear();
            self.images_changed();
        }
    }

    /// The rows of the alternate screen have new numbers; the first one's was `before`.
    pub(crate) fn move_alt_images(&mut self, before: u64) {
        let by = line_number(self.scrollback.pushed_lines()) - line_number(before);
        if let Some(images) = self.images.as_deref_mut() {
            for placement in &mut images.alt {
                placement.line = placement.line.saturating_add_signed(by);
            }
            self.images_changed();
        }
    }

    /// What the decoder made of the image being waited for.
    fn image_decoded(&mut self, result: Result<Picture, ImageError>) -> Option<(u32, Picture)> {
        let pending = self.images.as_deref_mut()?.pending.take()?;
        let shown = match (pending.request, result) {
            (Request::Kitty(command), result) => self.kitty_decoded(&command, result),
            (Request::Sixel(ground), Ok(picture)) => Some(self.show_sixel(ground, picture)),
            (Request::Inline(image), Ok(picture)) => Some(self.show_inline(image, picture)),
            (Request::Sixel(_) | Request::Inline(_), Err(error)) => {
                tracing::debug!(%error, "image not shown");
                None
            }
        };
        self.sweep_images();
        shown.filter(|(key, _)| self.has_image(*key))
    }

    /// Keeps the image of `picture` under a new key.
    fn add_image(&mut self, picture: &Picture, (id, number): (u32, u32)) -> u32 {
        let key = self.images_changed();
        let image = Image { key, id, number, size: picture.original, shown: picture.shown };
        self.images.get_or_insert_default().add(image);
        key
    }

    fn has_image(&self, key: u32) -> bool {
        self.images.as_deref().is_some_and(|images| images.by_key(key).is_some())
    }
}

impl<S: EventSink> Terminal<S> {
    /// Most bytes of pixels an image may take (larger ones are scaled down). At 0, the default,
    /// images are off: their sequences are ignored, and none is announced.
    pub fn set_image_room(&mut self, max_bytes: usize) {
        self.core.image_room = max_bytes;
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
        let Some(images) = self.core.images.as_deref_mut() else { return };
        let gone: Vec<u32> =
            images.list.iter().map(|image| image.key).filter(|&key| !keep(key)).collect();
        for &key in &gone {
            images.remove(key);
        }
        if !gone.is_empty() {
            self.core.images_changed();
        }
        self.core.sweep_images();
    }
}
