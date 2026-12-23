//! An X server in memory for the state machines' tests: its properties, and what was asked of it.

use std::collections::HashMap;

use super::owner::Request;
use super::{Atom, Atoms, Follow, NONE, Property, Server, Value, Window};

pub(super) const ATOMS: Atoms = Atoms {
    clipboard: 100,
    primary: 1,
    targets: 101,
    multiple: 102,
    timestamp: 103,
    incr: 104,
    atom: 4,
    atom_pair: 105,
    integer: 19,
    transfer: 106,
    formats: [PLAIN_UTF8, UTF8, 112, STRING, PNG],
};

/// Atoms of [`ATOMS`]' formats: `text/plain;charset=utf-8`, `UTF8_STRING`, `STRING`, `image/png`.
pub(super) const PLAIN_UTF8: Atom = 110;
pub(super) const UTF8: Atom = 111;
pub(super) const STRING: Atom = 31;
pub(super) const PNG: Atom = 113;

/// A property's type and bytes.
type Stored = (Atom, Vec<u8>);

#[derive(Debug, Default)]
pub(super) struct Fake {
    pub(super) properties: HashMap<(Window, Atom), Stored>,
    /// Every `ask`: window, selection, target.
    pub(super) asked: Vec<(Window, Atom, Atom)>,
    /// The property of every answer to a request.
    pub(super) answers: Vec<Atom>,
    pub(super) deleted: usize,
    pub(super) open: Vec<Window>,
    pub(super) followed: Vec<Window>,
    windows: Window,
}

impl Fake {
    /// The bytes a value has as a property.
    pub(super) fn bytes(value: Value<'_>) -> Vec<u8> {
        match value {
            Value::Bytes(bytes) => bytes.to_vec(),
            Value::Words(words) => words.iter().flat_map(|word| word.to_ne_bytes()).collect(),
        }
    }

    pub(super) fn set(&mut self, window: Window, kind: Atom, value: Value<'_>) {
        self.properties.insert((window, ATOMS.transfer), (kind, Self::bytes(value)));
    }
}

impl Server for Fake {
    fn open_window(&mut self) -> Option<Window> {
        self.windows += 1;
        self.open.push(self.windows);
        Some(self.windows)
    }

    fn close_window(&mut self, window: Window) {
        self.open.retain(|open| *open != window);
    }

    fn ask(&mut self, window: Window, selection: Atom, target: Atom) {
        self.asked.push((window, selection, target));
    }

    fn property(&mut self, window: Window, property: Atom, limit: usize) -> Property {
        match self.properties.get(&(window, property)) {
            None => Property::Absent,
            Some((_, bytes)) if bytes.len() > limit => Property::TooLong,
            Some((kind, bytes)) => Property::Value(*kind, bytes.clone()),
        }
    }

    fn delete(&mut self, window: Window, property: Atom) {
        self.properties.remove(&(window, property));
        self.deleted += 1;
    }

    fn put(&mut self, at: (Window, Atom), kind: Atom, value: Value<'_>) {
        assert_ne!(at.1, NONE);
        self.properties.insert(at, (kind, Self::bytes(value)));
    }

    fn follow(&mut self, window: Window, follow: Follow) {
        match follow {
            Follow::Start => self.followed.push(window),
            Follow::Stop => self.followed.retain(|followed| *followed != window),
        }
    }

    fn answer(&mut self, _request: &Request, property: Atom) {
        self.answers.push(property);
    }
}
