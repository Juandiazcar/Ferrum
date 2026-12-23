//! What the selections hold and who offers it, as the compositor's events tell. An offer is
//! announced, its formats follow, then a selection event says which board it is on; the offer it
//! replaces is given back to be destroyed.

use crate::clipboard::Board;
use crate::clipboard::format::{Format, Formats};

/// Another program's offer: how it is known in events, its handle and its formats.
#[derive(Debug)]
struct Offer<K, O> {
    key: K,
    handle: O,
    formats: Formats,
}

/// A board as the compositor tells it.
#[derive(Debug)]
enum Selection<K, O> {
    /// Never told: the compositor does not have this board.
    Unknown,
    /// Nobody offers anything.
    Nothing,
    /// Someone does.
    Offered(Offer<K, O>),
}

/// The offers known.
#[derive(Debug)]
pub(super) struct Offers<K, O> {
    announced: Vec<Offer<K, O>>,
    clipboard: Selection<K, O>,
    primary: Selection<K, O>,
}

impl<K, O> Default for Offers<K, O> {
    fn default() -> Self {
        let (clipboard, primary) = (Selection::Unknown, Selection::Unknown);
        Self { announced: Vec::new(), clipboard, primary }
    }
}

impl<K: PartialEq, O> Offers<K, O> {
    /// A new offer, on no board yet.
    pub(super) fn announce(&mut self, key: K, handle: O) {
        self.announced.push(Offer { key, handle, formats: Formats::default() });
    }

    /// The offer `key` comes as `mime` too; only the formats Ferrum knows are kept.
    pub(super) fn describe(&mut self, key: &K, mime: &str) {
        let offer = self.announced.iter_mut().find(|offer| offer.key == *key);
        if let (Some(offer), Some(format)) = (offer, Format::named(mime)) {
            offer.formats.insert(format);
        }
    }

    /// `board` holds the offer `key` now (`None`: nothing); returns the offers that are over: the
    /// one it replaces, and any announced before it and used by no board.
    pub(super) fn select(&mut self, board: Board, key: Option<&K>) -> Vec<O> {
        let mut over: Vec<O> = Vec::new();
        let mut now = Selection::Nothing;
        for offer in self.announced.drain(..) {
            if key == Some(&offer.key) {
                now = Selection::Offered(offer);
            } else {
                over.push(offer.handle);
            }
        }
        let slot = match board {
            Board::Clipboard => &mut self.clipboard,
            Board::Primary => &mut self.primary,
        };
        if let Selection::Offered(before) = std::mem::replace(slot, now) {
            over.push(before.handle);
        }
        over
    }

    fn selection(&self, board: Board) -> &Selection<K, O> {
        match board {
            Board::Clipboard => &self.clipboard,
            Board::Primary => &self.primary,
        }
    }

    /// Whether the compositor has `board` (the first selection event comes at once if so).
    pub(super) fn has(&self, board: Board) -> bool {
        !matches!(self.selection(board), Selection::Unknown)
    }

    /// The offer on `board` and the best of its formats in `wanted`, if any.
    pub(super) fn best(&self, board: Board, wanted: Formats) -> Option<(&O, Format)> {
        let Selection::Offered(offer) = self.selection(board) else { return None };
        Some((&offer.handle, offer.formats.and(wanted).best()?))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::clipboard::Images;

    const TEXT: &str = "text/plain;charset=utf-8";

    #[test]
    fn each_board_has_the_offer_the_compositor_selected() {
        let mut offers = Offers::default();
        let all = Formats::readable(Images::Accepted);
        assert!(!offers.has(Board::Clipboard) && offers.best(Board::Clipboard, all).is_none());
        offers.announce(1, "first");
        offers.describe(&1, "image/png");
        offers.describe(&1, "text/html");
        assert_eq!(offers.select(Board::Clipboard, Some(&1)), [""; 0]);
        offers.announce(2, "second");
        offers.describe(&2, TEXT);
        assert_eq!(offers.select(Board::Primary, Some(&2)), [""; 0]);
        assert_eq!(offers.best(Board::Clipboard, all), Some((&"first", Format::Png)));
        let text = Formats::readable(Images::Refused);
        assert_eq!(offers.best(Board::Clipboard, text), None, "an image only");
        assert_eq!(offers.best(Board::Primary, text), Some((&"second", Format::PlainUtf8)));
    }

    #[test]
    fn replaced_and_unused_offers_are_given_back() {
        let mut offers = Offers::default();
        offers.announce(1, "first");
        offers.select(Board::Clipboard, Some(&1));
        offers.announce(2, "unused");
        offers.announce(3, "third");
        assert_eq!(offers.select(Board::Clipboard, Some(&3)), ["unused", "first"]);
        assert_eq!(offers.select(Board::Clipboard, None), ["third"]);
        assert!(offers.has(Board::Clipboard), "empty, but there");
        assert!(!offers.has(Board::Primary), "never told: no primary selection here");
    }
}
