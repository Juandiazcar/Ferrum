//! Lists of what is known of images, inside the room of the images like their pixels
//! (`docs/03` §2): a list reserves what it allocates before it does.

use std::ops::{Deref, DerefMut};

use super::bytes::NoRoom;
use super::room::{ImageRoom, Reserved};

/// Items a list has space for at least, once it has one.
const LEAST: usize = 4;

/// A list that takes from the [`ImageRoom`] what it allocates. Nothing is allocated while it is
/// empty from the start.
#[derive(Debug)]
pub(crate) struct Records<T> {
    list: Vec<T>,
    held: Reserved,
}

impl<T> Records<T> {
    pub(crate) fn new(room: &ImageRoom) -> Self {
        Self { list: Vec::new(), held: room.nothing() }
    }

    /// An empty list with space for `count` items.
    pub(crate) fn with_capacity(count: usize, room: &ImageRoom) -> Result<Self, NoRoom> {
        let held = room.reserve(count.saturating_mul(size_of::<T>())).ok_or(NoRoom)?;
        Ok(Self { list: Vec::with_capacity(count), held })
    }

    /// The room it takes from.
    pub(crate) fn room(&self) -> &ImageRoom {
        self.held.room()
    }

    /// Makes space for one more item, so that the next [`insert`](Self::insert) cannot fail.
    pub(crate) fn make_room(&mut self) -> Result<(), NoRoom> {
        if self.list.len() < self.list.capacity() {
            return Ok(());
        }
        self.move_to(LEAST.max(2 * self.list.len()))
    }

    /// Moves the items to a list with space for `count`; both exist for a moment, and count.
    fn move_to(&mut self, count: usize) -> Result<(), NoRoom> {
        let mut list = Self::with_capacity(count, self.held.room())?;
        list.list.append(&mut self.list);
        *self = list;
        Ok(())
    }

    pub(crate) fn push(&mut self, item: T) -> Result<(), NoRoom> {
        self.insert(self.list.len(), item)
    }

    pub(crate) fn insert(&mut self, at: usize, item: T) -> Result<(), NoRoom> {
        self.make_room()?;
        self.list.insert(at.min(self.list.len()), item);
        Ok(())
    }

    /// Keeps the items `keep` accepts. A list that is mostly empty then gives space back, but for
    /// one more item.
    pub(crate) fn retain_mut(&mut self, keep: impl FnMut(&mut T) -> bool) {
        self.list.retain_mut(keep);
        let few = LEAST.max(2 * self.list.len());
        if 2 * few <= self.list.capacity() {
            // Without room for the copy it stays as large as it is, which is counted.
            let _larger = self.move_to(few);
        }
    }
}

impl<T> Deref for Records<T> {
    type Target = [T];

    fn deref(&self) -> &[T] {
        &self.list
    }
}

impl<T> DerefMut for Records<T> {
    fn deref_mut(&mut self) -> &mut [T] {
        &mut self.list
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_list_counts_what_it_allocates_and_gives_it_back() {
        let room = ImageRoom::new(1 << 20);
        let mut list = Records::new(&room);
        let counted = |list: &Records<u64>| list.list.capacity() * size_of::<u64>();
        assert_eq!(room.used(), 0);
        for item in 0..1_000 {
            list.push(item).unwrap();
            assert_eq!(room.used(), counted(&list));
        }
        list.retain_mut(|item| *item % 100 == 0);
        assert_eq!((list.len(), room.used()), (10, counted(&list)));
        assert!(room.used() < 400, "{}", room.used());
        drop(list);
        assert_eq!(room.used(), 0);
    }

    #[test]
    fn a_list_without_room_stays_as_it_is() {
        let room = ImageRoom::new(1 << 20);
        let mut list = Records::new(&room);
        (0..LEAST).for_each(|item| list.push(item).unwrap());
        room.set_limit(0);
        assert_eq!(list.push(9), Err(NoRoom));
        assert_eq!(*list, [0, 1, 2, 3]);
    }
}
