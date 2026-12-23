//! The images of a terminal and where they are shown. Nothing here exists until a program sends
//! an image (`docs/03` §3 rule 11), and all of it is bounded.

use super::kitty::Command;
use super::placement::{Fate, Placement, Scrolled};
use super::{ImageJob, ImageSource};
use crate::images::InlineImage;
use crate::limits::{MAX_IMAGES, MAX_PLACEMENTS};

/// An image whose pixels the owner of the terminal keeps.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Image {
    /// Its name between the terminal and its owner, never used twice.
    pub(crate) key: u32,
    /// The program's id and number for it (kitty graphics protocol), 0 for none.
    pub(crate) id: u32,
    pub(crate) number: u32,
    /// Its size as the program sent it, and as it is shown by default.
    pub(crate) size: (u32, u32),
    pub(crate) shown: (u32, u32),
}

/// What a program wants done with the image being decoded.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Request {
    /// What this command of the kitty graphics protocol says.
    Kitty(Box<Command>),
    /// Show an inline image of iTerm2.
    Inline(InlineImage),
    /// Show sixel data.
    Sixel(super::Ground),
}

/// An image a program sends in several commands (kitty graphics protocol).
#[derive(Debug)]
pub(crate) struct Transfer {
    /// The first of them.
    pub(crate) command: Command,
    pub(crate) bytes: Vec<u8>,
    pub(crate) state: TransferState,
}

/// Whether an image that comes in several commands can still be shown.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum TransferState {
    Good,
    /// It was refused, and the program told: the rest of its commands are dropped.
    Refused,
}

/// An image on its way through the decoder.
#[derive(Debug)]
pub(crate) struct Pending {
    pub(crate) request: Request,
    /// `None` once the owner of the terminal took it.
    pub(crate) job: Option<ImageJob>,
}

impl Pending {
    pub(crate) fn new(request: Request, source: ImageSource, max_bytes: usize) -> Self {
        Self { request, job: Some(ImageJob::new(source, max_bytes)) }
    }
}

/// The images, their placements on both screens, and the one on its way.
#[derive(Debug, Default)]
pub(crate) struct Images {
    /// Oldest first.
    pub(crate) list: Vec<Image>,
    /// In drawing order: by stacking order, then by the program's id.
    pub(crate) primary: Vec<Placement>,
    pub(crate) alt: Vec<Placement>,
    pub(crate) transfer: Option<Transfer>,
    /// The image being decoded.
    pub(crate) pending: Option<Pending>,
}

/// Which screen.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Page {
    Primary,
    Alternate,
}

impl Images {
    pub(crate) fn page(&mut self, page: Page) -> &mut Vec<Placement> {
        match page {
            Page::Primary => &mut self.primary,
            Page::Alternate => &mut self.alt,
        }
    }

    pub(crate) fn by_key(&self, key: u32) -> Option<&Image> {
        self.list.iter().find(|image| image.key == key)
    }

    /// The image of the program's `id`, or else its newest one of `number`.
    pub(crate) fn by_name(&self, id: u32, number: u32) -> Option<&Image> {
        if id != 0 {
            return self.list.iter().find(|image| image.id == id);
        }
        self.list.iter().rev().find(|image| number != 0 && image.number == number)
    }

    /// An id no image has, for an image that came with a number only.
    pub(crate) fn free_id(&self) -> u32 {
        let highest = self.list.iter().map(|image| image.id).max().unwrap_or(0);
        // Every id cannot be taken: there are at most MAX_IMAGES.
        let is_free = |id: &u32| *id != 0 && self.list.iter().all(|image| image.id != *id);
        std::iter::successors(Some(highest.wrapping_add(1)), |id| Some(id.wrapping_add(1)))
            .find(is_free)
            .unwrap_or(1)
    }

    /// Adds an image. At the limit the oldest one without placements goes, else the oldest one.
    pub(crate) fn add(&mut self, image: Image) {
        if self.list.len() >= MAX_IMAGES {
            let is_unused = |image: &&Image| !self.is_placed(image.key);
            let victim = self.list.iter().find(is_unused).or(self.list.first());
            if let Some(key) = victim.map(|image| image.key) {
                self.remove(key);
            }
        }
        self.list.push(image);
    }

    pub(crate) fn is_placed(&self, key: u32) -> bool {
        self.primary.iter().chain(&self.alt).any(|placement| placement.image == key)
    }

    /// Removes an image and its placements.
    pub(crate) fn remove(&mut self, key: u32) {
        self.list.retain(|image| image.key != key);
        self.primary.retain(|placement| placement.image != key);
        self.alt.retain(|placement| placement.image != key);
    }

    /// Adds a placement in drawing order; at the limit the first one goes.
    pub(crate) fn place(&mut self, page: Page, placement: Placement) {
        let Self { list, primary, alt, .. } = self;
        let placements = match page {
            Page::Primary => primary,
            Page::Alternate => alt,
        };
        if placements.len() >= MAX_PLACEMENTS {
            placements.remove(0);
        }
        let id_of = |key| list.iter().find(|i: &&Image| i.key == key).map_or(0, |i| i.id);
        let order = (placement.z, id_of(placement.image));
        let at = placements.partition_point(|other| (other.z, id_of(other.image)) <= order);
        placements.insert(at, placement);
    }

    /// Drops the images nothing can show again: those without a placement and without an id.
    pub(crate) fn sweep(&mut self) {
        let list = std::mem::take(&mut self.list);
        self.list = list.into_iter().filter(|i| i.id != 0 || self.is_placed(i.key)).collect();
    }

    /// Moves the placements of `page` with rows that scrolled.
    pub(crate) fn scroll(&mut self, page: Page, scrolled: &Scrolled) {
        self.page(page).retain_mut(|placement| placement.scroll(scrolled) == Fate::Stays);
    }

    /// Drops the primary screen's placements above line `first`: the history forgot them.
    pub(crate) fn forget_before(&mut self, first: u64) {
        self.primary.retain(|placement| placement.end() > first);
    }

    /// Whether there is nothing left to keep.
    pub(crate) fn is_empty(&self) -> bool {
        self.list.is_empty() && self.pending.is_none() && self.transfer.is_none()
    }
}
