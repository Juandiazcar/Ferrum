//! The images of a terminal and where they are shown. Nothing here exists until a program sends
//! an image (`docs/03` §3 rule 11), and all of it is bounded.

use super::kitty::Command;
use super::placement::{Area, Fate, Placement, Scrolled};
use super::{Ground, Hold, ImageJob, ImageRoom, ImageSource, NoRoom, Records, Reserved};
use crate::images::{InlineImage, Transfer};
use crate::limits::{MAX_IMAGE_WORK, MAX_IMAGES, MAX_PLACEMENTS};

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
#[derive(Debug)]
pub(crate) enum Request {
    /// What this command of the kitty graphics protocol says.
    Kitty(Box<Command>),
    /// Show an inline image of iTerm2.
    Inline(InlineImage),
    /// Show sixel data.
    Sixel(Ground),
}

/// An image on its way through the decoder.
#[derive(Debug)]
pub(crate) struct Pending {
    pub(crate) request: Request,
    /// `None` once the owner of the terminal took it.
    pub(crate) job: Option<ImageJob>,
}

impl Pending {
    pub(crate) fn new(request: Request, source: ImageSource, room: &ImageRoom) -> Self {
        Self { request, job: Some(ImageJob::new(source, room)) }
    }
}

/// What a terminal with images takes besides the lists of [`Images`]: itself, the commands of the
/// image being sent, of the one being decoded and of an answer, and the job its owner holds.
const OWN_BYTES: usize = size_of::<Images>() + 3 * size_of::<Command>() + size_of::<ImageJob>();

/// The images, their placements on both screens, and the one on its way.
#[derive(Debug)]
pub(crate) struct Images {
    /// Oldest first.
    pub(crate) list: Records<Image>,
    /// In drawing order: by stacking order, then by the program's id.
    pub(crate) primary: Records<Placement>,
    pub(crate) alt: Records<Placement>,
    pub(crate) transfer: Option<Transfer>,
    /// The image being decoded.
    pub(crate) pending: Option<Pending>,
    /// Rows that scrolled and whose placements were not moved yet.
    scrolled: Option<(Page, Scrolled)>,
    /// Placements made so far.
    serial: u64,
    /// An image may have lost its last placement.
    has_unplaced: bool,
    /// [`OWN_BYTES`].
    _own: Reserved,
}

/// Which screen.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Page {
    Primary,
    Alternate,
}

impl Images {
    pub(crate) fn new(room: &ImageRoom) -> Result<Self, NoRoom> {
        Ok(Self {
            list: Records::new(room),
            primary: Records::new(room),
            alt: Records::new(room),
            transfer: None,
            pending: None,
            scrolled: None,
            serial: 0,
            has_unplaced: false,
            _own: room.reserve(OWN_BYTES).ok_or(NoRoom)?,
        })
    }

    fn page(&mut self, page: Page) -> &mut Records<Placement> {
        match page {
            Page::Primary => &mut self.primary,
            Page::Alternate => &mut self.alt,
        }
    }

    /// The placements of `page`.
    pub(crate) fn shown(&self, page: Page) -> &Records<Placement> {
        match page {
            Page::Primary => &self.primary,
            Page::Alternate => &self.alt,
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

    /// Images and placements on both screens.
    pub(crate) fn count(&self) -> usize {
        self.list.len() + self.primary.len() + self.alt.len()
    }

    /// The numbers of the images that are placed, in order.
    pub(crate) fn placed_keys(&self) -> Vec<u32> {
        let placements = self.primary.iter().chain(self.alt.iter());
        let mut keys: Vec<u32> = placements.map(|placement| placement.image).collect();
        keys.sort_unstable();
        keys
    }

    /// Makes space for another image and for a placement on `page`.
    pub(crate) fn make_room(&mut self, page: Page) -> Result<(), NoRoom> {
        if self.list.len() < MAX_IMAGES {
            self.list.make_room()?;
        }
        if self.shown(page).len() < MAX_PLACEMENTS {
            self.page(page).make_room()?;
        }
        Ok(())
    }

    /// Adds an image. At the limit the oldest one without placements goes, else the oldest one.
    pub(crate) fn add(&mut self, image: Image) -> Result<(), NoRoom> {
        if self.list.len() >= MAX_IMAGES {
            let placed = self.placed_keys();
            let is_unused = |image: &&Image| placed.binary_search(&image.key).is_err();
            let victim = self.list.iter().find(is_unused).or_else(|| self.list.first());
            if let Some(key) = victim.map(|image| image.key) {
                self.remove(|image| image == key);
            }
        }
        self.has_unplaced = true;
        self.list.push(image)
    }

    /// Removes the images whose keys `goes` accepts, and their placements.
    pub(crate) fn remove(&mut self, goes: impl Fn(u32) -> bool) {
        self.list.retain_mut(|image| !goes(image.key));
        self.primary.retain_mut(|placement| !goes(placement.image));
        self.alt.retain_mut(|placement| !goes(placement.image));
    }

    /// Keeps the placements of `page` that `keep` accepts; whether one went.
    pub(crate) fn retain(&mut self, page: Page, keep: impl FnMut(&mut Placement) -> bool) -> bool {
        let placements = self.page(page);
        let before = placements.len();
        placements.retain_mut(keep);
        let is_less = placements.len() < before;
        self.has_unplaced |= is_less;
        is_less
    }

    /// Adds a placement in drawing order; at the limit the oldest one goes.
    pub(crate) fn place(&mut self, page: Page, mut placement: Placement) -> Result<(), NoRoom> {
        self.drop_oldest(page);
        self.serial += 1;
        placement.serial = self.serial;
        let id_of = |key| self.by_key(key).map_or(0, |image| image.id);
        let order = (placement.z, id_of(placement.image));
        let is_below = |other: &Placement| (other.z, id_of(other.image)) <= order;
        let at = self.shown(page).partition_point(is_below);
        self.page(page).insert(at, placement)
    }

    /// Whether an image that hangs on cells is on a cell of `area`.
    pub(crate) fn has_cells(&self, page: Page, area: &Area) -> bool {
        self.shown(page).iter().any(|placement| placement.is_on_cells(area))
    }

    /// Cuts `holes` out of the images that hang on cells, and leaves space for one more placement.
    /// Each part keeps the place of its image in the drawing order.
    pub(crate) fn cut(&mut self, page: Page, holes: &[Area], ground: Ground) {
        let list = self.shown(page);
        let mut count = 1;
        cut(list, holes, ground, &mut |_| count += 1);
        let Ok(mut parts) = Records::with_capacity(count, list.room()) else {
            if ground == Ground::Background {
                self.retain(page, |p| !holes.iter().any(|hole| p.is_on_cells(hole)));
            }
            return;
        };
        cut(list, holes, ground, &mut |part| {
            let _counted = parts.push(part);
        });
        *self.page(page) = parts;
        self.drop_oldest(page);
        self.has_unplaced = true;
    }

    /// Drops the oldest placements until there may be one more.
    fn drop_oldest(&mut self, page: Page) {
        let list = self.shown(page);
        if list.len() < MAX_PLACEMENTS {
            return;
        }
        if list.len() == MAX_PLACEMENTS {
            let oldest = list.iter().map(|placement| placement.serial).min();
            self.retain(page, |placement| Some(placement.serial) != oldest);
            return;
        }
        // The highest number that has to go: halved down to, however many go.
        let (mut low, mut high) = (0, self.serial);
        while low < high {
            let middle = low + (high - low) / 2;
            let left = list.iter().filter(|placement| placement.serial > middle).count();
            (low, high) = if left < MAX_PLACEMENTS { (low, middle) } else { (middle + 1, high) };
        }
        self.retain(page, |placement| placement.serial > high);
    }

    /// Drops the images nothing can show again: those without a placement and without an id.
    pub(crate) fn sweep(&mut self) {
        if std::mem::take(&mut self.has_unplaced) {
            let placed = self.placed_keys();
            self.list.retain_mut(|i| i.id != 0 || placed.binary_search(&i.key).is_ok());
        }
    }

    /// Rows of `page` scrolled. The placements move with them later ([`settle`](Self::settle)), all
    /// rows of a run of line feeds at once. `Some` when they had to be moved now, for the rows
    /// before these: whether one did.
    pub(crate) fn scroll(&mut self, page: Page, scrolled: Scrolled) -> Option<bool> {
        if let Some((of, before)) = &mut self.scrolled
            && *of == page
            && before.extend(&scrolled)
        {
            return None;
        }
        let settled = self.scrolled.is_some().then(|| self.settle());
        self.scrolled = Some((page, scrolled));
        settled
    }

    /// Moves the placements with the rows that scrolled; whether one did or went.
    pub(crate) fn settle(&mut self) -> bool {
        let Some((page, scrolled)) = self.scrolled.take() else { return false };
        let mut has_moved = false;
        let is_less = self.retain(page, |placement| {
            let before = (placement.line, placement.rows);
            let stays = placement.scroll(&scrolled) == Fate::Stays;
            has_moved |= before != (placement.line, placement.rows);
            stays
        });
        is_less || has_moved
    }

    /// Whether rows scrolled whose placements were not moved yet.
    pub(crate) fn is_settled(&self) -> bool {
        self.scrolled.is_none()
    }

    /// Drops the primary screen's placements above line `first`: the history forgot them.
    pub(crate) fn forget_before(&mut self, first: u64) {
        self.retain(Page::Primary, |placement| placement.end() > first);
    }

    /// Whether there is nothing left to keep.
    pub(crate) fn is_empty(&self) -> bool {
        self.list.is_empty() && self.pending.is_none() && self.transfer.is_none()
    }
}

/// Hands `list` without the cells of `holes` to `each`, in order. Holes for an image with a
/// background are always cut. Those under a transparent one only as far as the limits go: an image
/// that would fall into more parts stays whole.
// shortcut: erased parts of such an image show again through the transparent one, give every cell
// the number of its image if programs do that.
fn cut(list: &[Placement], holes: &[Area], ground: Ground, each: &mut dyn FnMut(Placement)) {
    let mut free = MAX_PLACEMENTS.saturating_sub(list.len() + 1);
    let mut work = MAX_IMAGE_WORK;
    for placement in list {
        let from = holes.partition_point(|hole| hole.lines.end <= placement.line);
        let to = holes.partition_point(|hole| hole.lines.start < placement.end());
        let near = holes.get(from..to).unwrap_or_default();
        let mut is_cut = placement.hold == Hold::Cells && !near.is_empty();
        if is_cut && ground == Ground::Text {
            let mut parts = 0;
            if near.len() <= work {
                placement.outside(near, &mut |_| parts += 1);
            }
            is_cut = near.len() <= work && parts <= free + 1;
            work = work.saturating_sub(near.len());
            free = if is_cut { free + 1 - parts } else { free };
        }
        if is_cut {
            placement.outside(near, each);
        } else {
            each(placement.clone());
        }
    }
}
