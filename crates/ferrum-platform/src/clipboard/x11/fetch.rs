//! Reading a selection (ICCCM §2.4, §2.7.2 for `INCR`). Each read has a window of its own, so a
//! late answer to one given up is never taken for another's: the owner is asked for its
//! `TARGETS`, then for the best format; an owner that does not list them is asked for each format
//! in turn. The answer comes whole or in parts. A read ends at its deadline.

use std::time::Instant;

use super::{Atom, Atoms, MAX_LIST_BYTES, NONE, Property, Server, Window, words};
use crate::clipboard::format::{Format, Formats};
use crate::clipboard::{Content, Finished, Images, MAX_READ_BYTES, MAX_READS, READ_TIMEOUT};

/// What a read waits for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Stage {
    /// The list of what the owner offers.
    Targets,
    /// The content in a format.
    Whole(Format),
    /// The next part of the content.
    Parts(Format),
}

/// Where the formats left to try come from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Basis {
    /// The owner lists them: one it refuses is a failure.
    Listed,
    /// It lists nothing: one it refuses is one it does not have.
    Guessed,
}

#[derive(Debug)]
struct Fetch {
    token: u64,
    selection: Atom,
    window: Window,
    left: Formats,
    basis: Basis,
    stage: Stage,
    bytes: Vec<u8>,
    deadline: Instant,
}

/// The answer of an owner (`SelectionNotify`).
#[derive(Debug, Clone, Copy)]
pub(super) struct Answer {
    pub(super) window: Window,
    pub(super) target: Atom,
    /// Where it is; [`NONE`] when refused (or there is no owner).
    pub(super) property: Atom,
}

/// The reads in progress.
#[derive(Debug, Default)]
pub(super) struct Fetches(Vec<Fetch>);

impl Fetches {
    /// Starts reading `selection` for `token`; the answer at once when it cannot start.
    pub(super) fn start(
        &mut self,
        (server, atoms): (&mut impl Server, &Atoms),
        (token, selection): (u64, Atom),
        images: Images,
        now: Instant,
    ) -> Option<Content> {
        if self.0.len() >= MAX_READS {
            tracing::warn!("too many clipboard reads wait for their owners");
            return Some(Content::Failed);
        }
        let Some(window) = server.open_window() else { return Some(Content::Failed) };
        server.ask(window, selection, atoms.targets);
        let (left, basis) = (Formats::readable(images), Basis::Guessed);
        let (stage, bytes, deadline) = (Stage::Targets, Vec::new(), now + READ_TIMEOUT);
        self.0.push(Fetch { token, selection, window, left, basis, stage, bytes, deadline });
        None
    }

    /// An owner answered.
    pub(super) fn answered(
        &mut self,
        (server, atoms): (&mut impl Server, &Atoms),
        answer: Answer,
    ) -> Option<Finished> {
        let room = self.room();
        let index = self.0.iter().position(|fetch| fetch.window == answer.window)?;
        let content = self.0.get_mut(index)?.answered((server, atoms), answer, room)?;
        self.end(server, index, content)
    }

    /// `window`'s transfer property has a new value: the next part of a content.
    pub(super) fn part(
        &mut self,
        (server, atoms): (&mut impl Server, &Atoms),
        window: Window,
    ) -> Option<Finished> {
        let room = self.room();
        let index = self.0.iter().position(|fetch| fetch.window == window)?;
        let content = self.0.get_mut(index)?.part((server, atoms), room)?;
        self.end(server, index, content)
    }

    /// Ends the reads whose time is over.
    pub(super) fn expire(&mut self, server: &mut impl Server, now: Instant) -> Vec<Finished> {
        let mut over = Vec::new();
        while let Some(index) = self.0.iter().position(|fetch| fetch.deadline <= now) {
            tracing::warn!("the program that owns the clipboard did not answer in time");
            over.extend(self.end(server, index, Content::Failed));
        }
        over
    }

    /// Fails every read: the connection is lost.
    pub(super) fn fail(&mut self) -> Vec<Finished> {
        self.0.drain(..).map(|fetch| (fetch.token, Content::Failed)).collect()
    }

    pub(super) fn deadline(&self) -> Option<Instant> {
        self.0.iter().map(|fetch| fetch.deadline).min()
    }

    /// Bytes the reads may still take together.
    fn room(&self) -> usize {
        let held = self.0.iter().map(|fetch| fetch.bytes.len()).sum();
        MAX_READ_BYTES.saturating_sub(held)
    }

    fn end(&mut self, server: &mut impl Server, at: usize, content: Content) -> Option<Finished> {
        let fetch = (at < self.0.len()).then(|| self.0.swap_remove(at))?;
        server.close_window(fetch.window);
        Some((fetch.token, content))
    }
}

impl Fetch {
    fn answered(
        &mut self,
        (server, atoms): (&mut impl Server, &Atoms),
        answer: Answer,
        room: usize,
    ) -> Option<Content> {
        let asked = match self.stage {
            Stage::Targets => atoms.targets,
            Stage::Whole(format) => atoms.target(format),
            Stage::Parts(_) => return None,
        };
        if answer.target != asked {
            return None;
        }
        let is_refused = answer.property == NONE;
        match self.stage {
            Stage::Targets => {
                if !is_refused {
                    self.list((server, atoms));
                }
                self.ask_next((server, atoms))
            }
            Stage::Whole(format) if is_refused => {
                self.left.remove(format);
                if self.basis == Basis::Listed {
                    return Some(Content::Failed);
                }
                self.ask_next((server, atoms))
            }
            Stage::Whole(format) => self.whole((server, atoms), format, room),
            Stage::Parts(_) => None,
        }
    }

    /// Keeps of the formats the ones the owner lists.
    fn list(&mut self, (server, atoms): (&mut impl Server, &Atoms)) {
        let listed = server.property(self.window, atoms.transfer, MAX_LIST_BYTES);
        server.delete(self.window, atoms.transfer);
        let Property::Value(kind, bytes) = listed else { return };
        if kind == atoms.incr {
            return; // a list this long is not one: the formats are guessed
        }
        let mut offered = Formats::default();
        words(&bytes).filter_map(|atom| atoms.format(atom)).for_each(|f| offered.insert(f));
        (self.left, self.basis) = (self.left.and(offered), Basis::Listed);
    }

    /// Asks for the best format left; with none the clipboard has nothing usable.
    fn ask_next(&mut self, (server, atoms): (&mut impl Server, &Atoms)) -> Option<Content> {
        let Some(format) = self.left.best() else { return Some(Content::Empty) };
        self.stage = Stage::Whole(format);
        server.ask(self.window, self.selection, atoms.target(format));
        None
    }

    fn whole(
        &mut self,
        (server, atoms): (&mut impl Server, &Atoms),
        format: Format,
        room: usize,
    ) -> Option<Content> {
        match server.property(self.window, atoms.transfer, room) {
            Property::Absent => Some(Content::Failed),
            Property::TooLong => Some(too_long()),
            Property::Value(kind, bytes) if kind == atoms.incr => {
                // Its value is the least size of what comes (ICCCM §2.7.2).
                if words(&bytes).next().is_some_and(|least| least as usize > room) {
                    return Some(too_long());
                }
                self.stage = Stage::Parts(format);
                server.delete(self.window, atoms.transfer); // the owner starts
                None
            }
            Property::Value(_, bytes) => Some(format.content(bytes)),
        }
    }

    fn part(
        &mut self,
        (server, atoms): (&mut impl Server, &Atoms),
        room: usize,
    ) -> Option<Content> {
        let Stage::Parts(format) = self.stage else { return None };
        match server.property(self.window, atoms.transfer, room) {
            Property::Absent => None, // deleted since: the next one is told
            Property::TooLong => Some(too_long()),
            Property::Value(_, part) => {
                if part.is_empty() {
                    return Some(format.content(std::mem::take(&mut self.bytes)));
                }
                self.bytes.extend_from_slice(&part);
                server.delete(self.window, atoms.transfer); // the owner goes on
                None
            }
        }
    }
}

fn too_long() -> Content {
    tracing::warn!("the content of the clipboard is too large");
    Content::Failed
}

#[cfg(test)]
#[path = "fetch_tests.rs"]
mod tests;
