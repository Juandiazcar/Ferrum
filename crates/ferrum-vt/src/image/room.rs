//! The memory all images of all sessions share (`docs/03` §2: a hard cap). Whatever holds data,
//! pixels or records of an image takes a [`Reserved`] part of it before it allocates: a transfer in
//! progress, a source waiting for its decoder, the buffers of the decoder, the picture, the lists
//! of images and of their places. Only finished pictures can be taken back; the one used longest
//! ago goes first, whichever session it is of.

use std::collections::BTreeMap;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use super::{PIXEL_BYTES, Picture};
use crate::limits::{MAX_IMAGES, MAX_PLACEMENTS};

/// Parts of the room that one image may fill before it is decoded, of [`SHARES`]: the others are
/// left for its decoder and its picture.
const SOURCE_SHARES: usize = 2;
const SHARES: usize = 3;
/// Part of the room below which a picture is not worth showing, when it has to be scaled down.
const LEAST_PICTURE: usize = 32;

/// The name of a picture: its album and the number of the image.
type Name = (u64, u32);

/// Bytes that keeping a picture takes besides its pixels: its entries in the two maps of [`Kept`].
/// The nodes of a `BTreeMap` are at least 5 of 11 full, and the ones above them few.
pub(crate) const PICTURE_RECORD: usize = 3 * (size_of::<(Name, Held)>() + size_of::<(u64, Name)>());
/// Bytes of the room that are never handed out: the first node of each map, which may hold a
/// single entry, and the lists that a command and, on another thread, a reflow make and drop at
/// once: numbers of the images placed on both screens, and the old and new lines of one.
pub(crate) const ROOM_RECORD: usize = 32 * 1_024;

const _: () = {
    let nodes = 12 * (size_of::<(Name, Held)>() + size_of::<(u64, Name)>());
    let command = 3 * MAX_PLACEMENTS * size_of::<u32>() + MAX_IMAGES * size_of::<u32>();
    let reflow = MAX_PLACEMENTS * size_of::<(u64, u64)>();
    assert!(nodes + command + reflow <= ROOM_RECORD);
    assert!(PICTURE_RECORD <= 512, "PROGRESS.md says half a kilobyte");
};

/// The room of the images, shared by all its clones. Without one a terminal ignores images.
#[derive(Clone)]
pub struct ImageRoom(Arc<Shared>);

struct Shared {
    limit: AtomicUsize,
    /// Bytes reserved, the pictures included.
    used: AtomicUsize,
    /// Pictures taken back so far.
    evicted: AtomicU64,
    kept: Mutex<Kept>,
}

/// The pictures of the albums.
#[derive(Default)]
struct Kept {
    pictures: BTreeMap<Name, Held>,
    /// Their names by the count of uses when they were last used: the first one goes first.
    order: BTreeMap<u64, Name>,
    /// Bytes they reserve.
    bytes: usize,
    /// Counts the uses of the pictures.
    uses: u64,
    /// Albums handed out.
    albums: u64,
}

struct Held {
    picture: Picture,
    /// The count of uses when it was last used.
    used: u64,
}

impl ImageRoom {
    /// A room of `limit` bytes; 0: images are off.
    pub fn new(limit: usize) -> Self {
        Self(Arc::new(Shared {
            limit: AtomicUsize::new(limit),
            used: AtomicUsize::new(0),
            evicted: AtomicU64::new(0),
            kept: Mutex::default(),
        }))
    }

    /// Most bytes the images may take together.
    pub fn limit(&self) -> usize {
        self.0.limit.load(Ordering::Acquire)
    }

    /// Most bytes of one image before it is decoded.
    pub fn source_limit(&self) -> usize {
        self.limit() / SHARES * SOURCE_SHARES
    }

    /// Changes the limit; pictures over a smaller one go now.
    pub fn set_limit(&self, limit: usize) {
        self.0.limit.store(limit, Ordering::Release);
        while self.used() > self.capacity() && self.evict_one() {}
    }

    /// Bytes reserved now.
    pub fn used(&self) -> usize {
        self.0.used.load(Ordering::Acquire)
    }

    /// Changes when a picture was taken back to make room: an album may have lost some.
    pub fn evictions(&self) -> u64 {
        self.0.evicted.load(Ordering::Acquire)
    }

    /// A place for the pictures of one terminal.
    pub fn album(&self) -> Album {
        let mut kept = self.kept();
        kept.albums += 1;
        Album { room: self.clone(), number: kept.albums }
    }

    fn kept(&self) -> MutexGuard<'_, Kept> {
        self.0.kept.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Bytes that can be reserved in all.
    fn capacity(&self) -> usize {
        self.limit().saturating_sub(ROOM_RECORD)
    }

    fn free(&self) -> usize {
        self.capacity().saturating_sub(self.used())
    }

    /// Takes `bytes` if they are free.
    fn take(&self, bytes: usize) -> bool {
        let most = self.capacity();
        let taken = |used: usize| used.checked_add(bytes).filter(|&used| used <= most);
        self.0.used.try_update(Ordering::AcqRel, Ordering::Acquire, taken).is_ok()
    }

    /// Drops the picture used longest ago; false when there is none.
    fn evict_one(&self) -> bool {
        let mut kept = self.kept();
        let Some((_, &oldest)) = kept.order.first_key_value() else { return false };
        kept.remove(oldest);
        self.0.evicted.fetch_add(1, Ordering::AcqRel);
        true
    }

    /// Drops old pictures until `bytes` are free; false, and drops none, when that is not enough.
    fn make_free(&self, bytes: usize) -> bool {
        if self.free() >= bytes {
            return true;
        }
        let pictures = self.kept().bytes;
        if self.free().saturating_add(pictures) < bytes {
            return false;
        }
        while self.free() < bytes {
            if !self.evict_one() {
                return false;
            }
        }
        true
    }

    /// An empty part, to be grown.
    pub(crate) fn nothing(&self) -> Reserved {
        Reserved { room: self.clone(), bytes: 0 }
    }

    pub(crate) fn reserve(&self, bytes: usize) -> Option<Reserved> {
        let mut reserved = self.nothing();
        reserved.grow(bytes).then_some(reserved)
    }

    /// The `wanted` bytes of a picture, or what is left when that is still worth it, and those of
    /// its record ([`PICTURE_RECORD`]).
    pub(crate) fn reserve_picture(&self, wanted: usize) -> Option<Reserved> {
        let least = self.limit() / LEAST_PICTURE;
        let wanted = wanted.saturating_add(PICTURE_RECORD);
        let mut bytes = wanted;
        loop {
            let reserved = self.reserve(bytes);
            if reserved.is_some() {
                return reserved;
            }
            // Another thread may take some of what is left: then there is less.
            bytes = self.free().saturating_add(self.kept().bytes).min(wanted);
            if bytes < least.max(PICTURE_RECORD + PIXEL_BYTES) {
                return None;
            }
        }
    }
}

impl std::fmt::Debug for ImageRoom {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "ImageRoom({} of {} bytes)", self.used(), self.limit())
    }
}

/// A part of the room, given back when it is dropped.
pub(crate) struct Reserved {
    room: ImageRoom,
    bytes: usize,
}

impl Reserved {
    pub(crate) fn bytes(&self) -> usize {
        self.bytes
    }

    pub(crate) fn room(&self) -> &ImageRoom {
        &self.room
    }

    /// Takes `bytes` more; false when they are not there.
    pub(crate) fn grow(&mut self, bytes: usize) -> bool {
        // Another thread may take what was made free: then it is made again.
        while !self.room.take(bytes) {
            if !self.room.make_free(bytes) {
                return false;
            }
        }
        self.bytes += bytes;
        true
    }

    /// Gives back all but `bytes`.
    pub(crate) fn shrink_to(&mut self, bytes: usize) {
        let less = self.bytes.saturating_sub(bytes);
        self.room.0.used.fetch_sub(less, Ordering::AcqRel);
        self.bytes -= less;
    }
}

impl Drop for Reserved {
    fn drop(&mut self) {
        self.shrink_to(0);
    }
}

impl std::fmt::Debug for Reserved {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Reserved({})", self.bytes)
    }
}

impl Kept {
    fn remove(&mut self, name: Name) {
        if let Some(held) = self.pictures.remove(&name) {
            self.order.remove(&held.used);
            self.bytes = self.bytes.saturating_sub(held.picture.held.bytes());
        }
    }
}

/// The pictures of one terminal, by the numbers it gave them; they go with it.
#[derive(Debug)]
pub struct Album {
    room: ImageRoom,
    number: u64,
}

impl Album {
    /// Keeps the picture of image `key`, until the room is needed.
    pub fn keep(&self, key: u32, picture: Picture) {
        let mut kept = self.room.kept();
        kept.remove((self.number, key));
        kept.uses += 1;
        kept.bytes += picture.held.bytes();
        let used = kept.uses;
        kept.order.insert(used, (self.number, key));
        kept.pictures.insert((self.number, key), Held { picture, used });
    }

    /// Whether image `key` is still there.
    pub fn has(&self, key: u32) -> bool {
        self.room.kept().pictures.contains_key(&(self.number, key))
    }

    /// Reads the picture of image `key`, which counts as a use of it.
    pub fn read<R>(&self, key: u32, read: impl FnOnce(&Picture) -> R) -> Option<R> {
        let mut kept = self.room.kept();
        let Kept { pictures, order, uses, .. } = &mut *kept;
        let name = (self.number, key);
        let held = pictures.get_mut(&name)?;
        *uses += 1;
        order.remove(&std::mem::replace(&mut held.used, *uses));
        order.insert(*uses, name);
        Some(read(&held.picture))
    }

    /// Drops the pictures `keep` refuses.
    pub fn retain(&self, keep: impl Fn(u32) -> bool) {
        let mut kept = self.room.kept();
        let gone: Vec<u32> =
            kept.of(self.number).map(|(key, _)| key).filter(|&k| !keep(k)).collect();
        for key in gone {
            kept.remove((self.number, key));
        }
    }

    /// Bytes its pictures take.
    pub fn bytes(&self) -> usize {
        self.room.kept().of(self.number).map(|(_, held)| held.picture.pixels.len()).sum()
    }
}

impl Kept {
    fn of(&self, album: u64) -> impl Iterator<Item = (u32, &Held)> {
        self.pictures.range((album, 0)..=(album, u32::MAX)).map(|(&(_, key), held)| (key, held))
    }
}

impl Drop for Album {
    fn drop(&mut self) {
        self.retain(|_| false);
    }
}
