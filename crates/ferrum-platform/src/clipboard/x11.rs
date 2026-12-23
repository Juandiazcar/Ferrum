//! The X11 selections `CLIPBOARD` and `PRIMARY` (ICCCM §2), served by events. The two state
//! machines, the owner's ([`owner`]) and the reader's ([`fetch`]), speak to the X server through
//! the [`Server`] trait, so they are tested with a fake; `link` is the real connection.

use super::Board;
use super::format::Format;

#[cfg(test)]
mod fake;
mod fetch;
#[cfg(target_os = "linux")]
mod link;
mod owner;

#[cfg(target_os = "linux")]
pub(super) use link::X11;

/// An X11 window id.
type Window = u32;
/// An X11 atom.
type Atom = u32;

/// No property and no target.
const NONE: Atom = 0;
/// Bytes of a transfer's part, and the size above which a text goes in parts (`INCR`). Reason: a
/// request may be 256 KiB on any X server; a quarter leaves room and is what other toolkits use.
const PART_BYTES: usize = 64 * 1_024;
/// Most bytes of a list of atoms read from another program (`TARGETS`, `MULTIPLE`). Reason: 16 384
/// atoms; owners offer dozens.
const MAX_LIST_BYTES: usize = 64 * 1_024;

/// The atoms of the protocol.
#[derive(Debug, Clone, Copy)]
struct Atoms {
    clipboard: Atom,
    primary: Atom,
    targets: Atom,
    multiple: Atom,
    timestamp: Atom,
    incr: Atom,
    atom: Atom,
    atom_pair: Atom,
    integer: Atom,
    /// Ferrum's own property, where answers to its reads are put.
    transfer: Atom,
    /// The atoms of [`Format::ALL`].
    formats: [Atom; Format::ALL.len()],
}

impl Atoms {
    /// The selection of `board`.
    const fn selection(&self, board: Board) -> Atom {
        match board {
            Board::Clipboard => self.clipboard,
            Board::Primary => self.primary,
        }
    }

    /// The board of `selection`.
    fn board(&self, selection: Atom) -> Option<Board> {
        [Board::Clipboard, Board::Primary]
            .into_iter()
            .find(|board| self.selection(*board) == selection)
    }

    /// The format a target or a property type names.
    fn format(&self, atom: Atom) -> Option<Format> {
        Format::ALL.into_iter().zip(self.formats).find(|(_, named)| *named == atom).map(|(f, _)| f)
    }

    /// The target that names `format`.
    fn target(&self, format: Format) -> Atom {
        Format::ALL
            .into_iter()
            .zip(self.formats)
            .find(|(named, _)| *named == format)
            .map_or(NONE, |(_, atom)| atom)
    }
}

/// A property's new value.
#[derive(Debug, Clone, Copy)]
enum Value<'a> {
    /// Bytes (format 8).
    Bytes(&'a [u8]),
    /// Numbers or atoms (format 32).
    Words(&'a [u32]),
}

/// A property that was read.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Property {
    /// There is none.
    Absent,
    /// It holds more bytes than asked for.
    TooLong,
    /// Its type and bytes (numbers in the machine's byte order).
    Value(Atom, Vec<u8>),
}

/// The numbers a property of format 32 holds.
fn words(bytes: &[u8]) -> impl Iterator<Item = u32> + '_ {
    bytes.as_chunks::<4>().0.iter().map(|word| u32::from_ne_bytes(*word))
}

/// Whether the property changes of a window are told.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Follow {
    /// From now on.
    Start,
    /// No longer.
    Stop,
}

/// What the state machines ask of the X server. An error of the connection is kept by the
/// implementation (it then is given up as a whole), so nothing here fails.
trait Server {
    /// A new window of Ferrum's that tells its property changes; `None` when there is none.
    fn open_window(&mut self) -> Option<Window>;
    /// Ends a window of Ferrum's.
    fn close_window(&mut self, window: Window);
    /// Asks the owner of `selection` for `target`, to be put on `window`'s transfer property.
    fn ask(&mut self, window: Window, selection: Atom, target: Atom);
    /// Reads a property of at most `limit` bytes.
    fn property(&mut self, window: Window, property: Atom, limit: usize) -> Property;
    /// Deletes a property (its writer is told: the sign to go on with an `INCR` transfer).
    fn delete(&mut self, window: Window, property: Atom);
    /// Sets the property `at` of another program's window.
    fn put(&mut self, at: (Window, Atom), kind: Atom, value: Value<'_>);
    /// Starts or stops hearing of the property changes of another program's window.
    fn follow(&mut self, window: Window, follow: Follow);
    /// Tells the requestor that its answer is in `property` ([`NONE`]: refused).
    fn answer(&mut self, request: &owner::Request, property: Atom);
}
