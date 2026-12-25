//! Deleting images (kitty graphics protocol, *Deleting images*).

use crate::core::Core;
use crate::events::EventSink;
use crate::image::{Command, Hold, Images, Placement};

/// Whether the images that lose their last placement go too: the capital letters of `d`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Pixels {
    Kept,
    Freed,
}

/// Which placements a command deletes.
struct Target {
    /// The letter, in lower case.
    what: u8,
    /// The number of the line on top of the screen.
    first: u64,
    /// The cell the command names: line and column.
    cell: (u64, u64),
    /// The image it names, for `i` and `n`.
    image: Option<u32>,
    /// The images whose ids are in its range, for `r`, in order.
    range: Vec<u32>,
    id: u32,
    z: i32,
}

impl Target {
    fn takes(&self, placement: &Placement) -> bool {
        let (line, col) = self.cell;
        match self.what {
            b'a' => placement.end() > self.first,
            b'i' | b'n' => {
                Some(placement.image) == self.image && (self.id == 0 || self.id == placement.id)
            }
            b'c' | b'p' => placement.covers(line, col),
            b'q' => placement.covers(line, col) && placement.z == self.z,
            b'r' => self.range.binary_search(&placement.image).is_ok(),
            b'x' => placement.covers_col(col) && placement.end() > self.first,
            b'y' => placement.covers_line(line),
            b'z' => placement.z == self.z,
            _ => false,
        }
    }

    /// Whether the command names image `key`, shown or not.
    fn names(&self, key: u32) -> bool {
        match self.what {
            b'i' | b'n' => self.image == Some(key) && self.id == 0,
            b'r' => self.range.binary_search(&key).is_ok(),
            _ => false,
        }
    }
}

impl<S: EventSink> Core<S> {
    /// `a=d`. An image still being sent was already given up (`kitty_graphics`).
    pub(super) fn kitty_delete(&mut self, command: &Command) {
        let letter = Some(command.letter(b'd')).filter(|&letter| letter != 0).unwrap_or(b'a');
        let pixels = if letter.is_ascii_uppercase() { Pixels::Freed } else { Pixels::Kept };
        let what = letter.to_ascii_lowercase();
        let first = self.first_line();
        let cursor = self.screen().cursor;
        let place = |value: usize| u64::try_from(value).unwrap_or(u64::MAX);
        let (row, col) = if what == b'c' {
            (place(cursor.y), place(cursor.x))
        } else {
            let at = |key| u64::from(command.number(key).saturating_sub(1));
            (at(b'y'), at(b'x'))
        };
        let page = self.page();
        let Some(images) = self.settled_images() else { return };
        let named = match what {
            b'i' => images.by_name(command.number(b'i'), 0),
            b'n' => images.by_name(0, command.number(b'I')),
            _ => None,
        };
        let ids = command.number(b'x').max(1)..=command.number(b'y');
        let in_range = images.list.iter().filter(|image| what == b'r' && ids.contains(&image.id));
        let mut range: Vec<u32> = in_range.map(|image| image.key).collect();
        range.sort_unstable();
        let target = Target {
            what,
            first,
            cell: (first.saturating_add(row), col),
            image: named.map(|image| image.key),
            range,
            id: command.number(b'p'),
            z: command.z(),
        };
        if delete(images, page, &target, pixels) {
            self.images_changed();
        }
        self.sweep_images();
    }
}

/// Whether anything was deleted.
fn delete(images: &mut Images, page: crate::image::Page, target: &Target, pixels: Pixels) -> bool {
    let mut lost = Vec::new();
    let mut is_changed = images.retain(page, |placement| {
        let goes = placement.hold == Hold::Line && target.takes(placement);
        if goes {
            lost.push(placement.image);
        }
        !goes
    });
    if pixels == Pixels::Kept {
        return is_changed;
    }
    lost.sort_unstable();
    let goes = |key| lost.binary_search(&key).is_ok() || target.names(key);
    let named = images.list.iter().map(|image| image.key).filter(|&key| goes(key));
    let mut named: Vec<u32> = named.collect();
    if !named.is_empty() {
        let placed = images.placed_keys();
        named.retain(|key| placed.binary_search(key).is_err());
        named.sort_unstable();
        images.remove(|key| named.binary_search(&key).is_ok());
        is_changed |= !named.is_empty();
    }
    is_changed
}
