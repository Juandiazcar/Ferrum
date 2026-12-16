//! Owning the selections (ICCCM §2.2 to §2.6): the copied texts, and the answers to the programs
//! that ask for them: `TARGETS`, `TIMESTAMP`, `MULTIPLE` and the text formats, whole or, when
//! long, in parts (`INCR`), each part once the requestor deleted the one before.

use std::sync::Arc;
use std::time::Instant;

use super::{
    Atom, Atoms, Follow, MAX_LIST_BYTES, NONE, PART_BYTES, Property, Server, Value, Window, words,
};
use crate::clipboard::format::Format;
use crate::clipboard::{Board, MAX_SENDS, SEND_TIMEOUT};

/// Most conversions of one `MULTIPLE` request. Reason: a requestor asks for a few formats of the
/// same text; more than all of them is refused.
const MAX_CONVERSIONS: usize = 16;
/// The formats a text is given in.
const OFFERED: [Format; 4] = [Format::PlainUtf8, Format::Utf8, Format::Plain, Format::Latin1];

/// A program's request for a selection (`SelectionRequest`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Request {
    pub(super) requestor: Window,
    pub(super) selection: Atom,
    pub(super) target: Atom,
    pub(super) property: Atom,
    pub(super) time: u32,
}

/// A text on a selection, and the server's time when Ferrum took it.
#[derive(Debug, Clone)]
struct Held {
    text: Arc<str>,
    since: u32,
}

/// A long text on its way to a requestor.
#[derive(Debug)]
struct Sending {
    at: (Window, Atom),
    kind: Atom,
    bytes: Arc<[u8]>,
    sent: usize,
    deadline: Instant,
}

/// The selections Ferrum owns and the transfers in progress.
#[derive(Debug, Default)]
pub(super) struct Owner {
    clipboard: Option<Held>,
    primary: Option<Held>,
    sending: Vec<Sending>,
}

impl Owner {
    fn slot(&mut self, board: Board) -> &mut Option<Held> {
        match board {
            Board::Clipboard => &mut self.clipboard,
            Board::Primary => &mut self.primary,
        }
    }

    /// Ferrum owns `board` since the server's time `since`, with `text` on it.
    pub(super) fn hold(&mut self, board: Board, text: &str, since: u32) {
        *self.slot(board) = Some(Held { text: text.into(), since });
    }

    /// Another program took `board` (`SelectionClear`). Transfers under way go on.
    pub(super) fn lose(&mut self, board: Board) {
        *self.slot(board) = None;
    }

    /// The text on `board`, if Ferrum owns it.
    pub(super) fn text(&mut self, board: Board) -> Option<&str> {
        self.slot(board).as_ref().map(|held| &*held.text)
    }

    /// Answers `request`.
    pub(super) fn request(
        &mut self,
        (server, atoms): (&mut impl Server, &Atoms),
        request: &Request,
        now: Instant,
    ) {
        // An old requestor gives no property and means the target's name (ICCCM §2.2).
        let property = if request.property == NONE { request.target } else { request.property };
        let held = atoms.board(request.selection).and_then(|board| self.slot(board).clone());
        let is_answered = held.is_some_and(|held| {
            let to = (request.requestor, property);
            if request.target == atoms.multiple {
                request.property != NONE && self.several((server, atoms), &held, to, now)
            } else {
                self.convert((server, atoms), &held, (to, request.target), now)
            }
        });
        server.answer(request, if is_answered { property } else { NONE });
    }

    /// `MULTIPLE`: the property at `to` lists targets and properties; a target that is refused is
    /// replaced by none in it (ICCCM §2.6.2).
    fn several(
        &mut self,
        (server, atoms): (&mut impl Server, &Atoms),
        held: &Held,
        to: (Window, Atom),
        now: Instant,
    ) -> bool {
        let Property::Value(_, list) = server.property(to.0, to.1, MAX_LIST_BYTES) else {
            return false;
        };
        let mut list: Vec<u32> = words(&list).collect();
        if list.len() > MAX_CONVERSIONS * 2 {
            return false;
        }
        for [target, property] in list.as_chunks_mut::<2>().0 {
            let at = (to.0, *property);
            if *property == NONE || !self.convert((server, atoms), held, (at, *target), now) {
                *target = NONE;
            }
        }
        server.put(to, atoms.atom_pair, Value::Words(&list));
        true
    }

    /// Puts the text as `target` at `at`; `false` when it is not given so.
    fn convert(
        &mut self,
        (server, atoms): (&mut impl Server, &Atoms),
        held: &Held,
        (at, target): ((Window, Atom), Atom),
        now: Instant,
    ) -> bool {
        if target == atoms.targets {
            let mut all = vec![atoms.targets, atoms.multiple, atoms.timestamp];
            all.extend(OFFERED.map(|format| atoms.target(format)));
            server.put(at, atoms.atom, Value::Words(&all));
            return true;
        }
        if target == atoms.timestamp {
            server.put(at, atoms.integer, Value::Words(&[held.since]));
            return true;
        }
        let Some(format) = atoms.format(target).filter(|format| OFFERED.contains(format)) else {
            return false;
        };
        let bytes = bytes_as(format, &held.text);
        if bytes.len() <= PART_BYTES {
            server.put(at, target, Value::Bytes(&bytes));
            return true;
        }
        let deadline = now + SEND_TIMEOUT;
        self.send((server, atoms), Sending { at, kind: target, bytes, sent: 0, deadline })
    }

    /// Starts sending in parts: their total size first, and a part each time the property is
    /// deleted (ICCCM §2.7.2).
    fn send(&mut self, (server, atoms): (&mut impl Server, &Atoms), sending: Sending) -> bool {
        self.sending.retain(|other| other.at != sending.at); // asked again: start over
        if self.sending.len() >= MAX_SENDS {
            tracing::warn!("too many programs read the clipboard at once");
            return false;
        }
        server.follow(sending.at.0, Follow::Start);
        let size = u32::try_from(sending.bytes.len()).unwrap_or(u32::MAX);
        server.put(sending.at, atoms.incr, Value::Words(&[size]));
        self.sending.push(sending);
        true
    }

    /// A requestor deleted the property at `at`: it took the last part, the next one is put. An
    /// empty one ends the transfer.
    pub(super) fn taken(&mut self, server: &mut impl Server, at: (Window, Atom), now: Instant) {
        let Some(index) = self.sending.iter().position(|sending| sending.at == at) else { return };
        let Some(sending) = self.sending.get_mut(index) else { return };
        let rest = sending.bytes.get(sending.sent..).unwrap_or_default();
        let part = rest.get(..PART_BYTES).unwrap_or(rest);
        server.put(at, sending.kind, Value::Bytes(part));
        sending.sent += part.len();
        sending.deadline = now + SEND_TIMEOUT;
        if part.is_empty() {
            self.end(server, index);
        }
    }

    /// Drops the transfers whose requestor stopped reading.
    pub(super) fn expire(&mut self, server: &mut impl Server, now: Instant) {
        while let Some(index) = self.sending.iter().position(|sending| sending.deadline <= now) {
            tracing::debug!("a program stopped reading the clipboard");
            self.end(server, index);
        }
    }

    fn end(&mut self, server: &mut impl Server, index: usize) {
        let (window, _) = self.sending.swap_remove(index).at;
        if !self.sending.iter().any(|sending| sending.at.0 == window) {
            server.follow(window, Follow::Stop);
        }
    }

    pub(super) fn deadline(&self) -> Option<Instant> {
        self.sending.iter().map(|sending| sending.deadline).min()
    }
}

/// `text` in `format`. Latin-1 has no more than 256 characters: `?` stands for the others.
fn bytes_as(format: Format, text: &Arc<str>) -> Arc<[u8]> {
    if format == Format::Latin1 {
        return text.chars().map(|c| u8::try_from(c).unwrap_or(b'?')).collect();
    }
    Arc::from(Arc::clone(text))
}

#[cfg(test)]
#[path = "owner_tests.rs"]
mod tests;
