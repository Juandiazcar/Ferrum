//! Editing a layout (`FR-UI-004`, `docs/09` §4): show another session in a pane, split a pane,
//! swap two panes, take a pane out, move a divider and share the space evenly.
//!
//! Every edit keeps the tree valid: one pane per session, ratios in 1..=999 and nesting within
//! [`MAX_LAYOUT_DEPTH`]. The walks recurse; a layout that passed [`Layout::validate`] (every
//! layout read from a file or the protocol) is at most [`MAX_LAYOUT_DEPTH`] deep, which bounds
//! the stack.

use super::{Axis, Layout, MAX_LAYOUT_DEPTH, RATIO_SCALE};
use crate::project::SessionKey;

/// The share of a new split's first child: half (per mille).
const HALF: u16 = RATIO_SCALE / 2;

/// Which side of a pane a new pane goes on.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Side {
    /// Left of it (horizontal split) or above it (vertical split).
    Before,
    /// Right of it or below it.
    After,
}

impl Layout {
    /// Whether a pane shows `session`.
    pub fn contains(&self, session: SessionKey) -> bool {
        self.depth_of(session).is_some()
    }

    /// The first pane, left to right and top to bottom.
    pub fn first_pane(&self) -> SessionKey {
        match self {
            Self::Pane { session } => *session,
            Self::Split { first, .. } => first.first_pane(),
        }
    }

    /// How many splits hold the pane of `session`; `None` when no pane shows it.
    pub fn depth_of(&self, session: SessionKey) -> Option<usize> {
        match self {
            Self::Pane { session: shown } => (*shown == session).then_some(0),
            Self::Split { first, second, .. } => {
                let inner = first.depth_of(session).or_else(|| second.depth_of(session))?;
                Some(inner.saturating_add(1))
            }
        }
    }

    /// The pane of `session` shows `new` instead; `false` (nothing changed) when no pane shows
    /// `session` or one already shows `new`.
    pub fn replace(&mut self, session: SessionKey, new: SessionKey) -> bool {
        if self.contains(new) {
            return false;
        }
        match self.pane_mut(session) {
            Some(node) => {
                *node = Self::Pane { session: new };
                true
            }
            None => false,
        }
    }

    /// The panes of `a` and `b` trade places; `false` when either is missing or they are one.
    pub fn swap(&mut self, a: SessionKey, b: SessionKey) -> bool {
        if a == b || !self.contains(a) || !self.contains(b) {
            return false;
        }
        self.trade(a, b);
        true
    }

    fn trade(&mut self, a: SessionKey, b: SessionKey) {
        match self {
            Self::Pane { session } if *session == a => *session = b,
            Self::Pane { session } if *session == b => *session = a,
            Self::Pane { .. } => {}
            Self::Split { first, second, .. } => {
                first.trade(a, b);
                second.trade(a, b);
            }
        }
    }

    /// Splits the pane of `beside` along `axis` and shows `new` on `side` of it, each with half
    /// of the space; `false` when no pane shows `beside`, one already shows `new`, or the split
    /// would nest deeper than [`MAX_LAYOUT_DEPTH`].
    pub fn split(&mut self, beside: SessionKey, new: SessionKey, axis: Axis, side: Side) -> bool {
        let Some(depth) = self.depth_of(beside) else { return false };
        if depth >= MAX_LAYOUT_DEPTH || self.contains(new) {
            return false;
        }
        let Some(node) = self.pane_mut(beside) else { return false };
        let (old, added) =
            (Box::new(Self::Pane { session: beside }), Box::new(Self::Pane { session: new }));
        let (first, second) = match side {
            Side::Before => (added, old),
            Side::After => (old, added),
        };
        *node = Self::Split { axis, ratio: HALF, first, second };
        true
    }

    /// The layout without the pane of `session`: its sibling takes the place of their split.
    /// `None` when the layout was that pane alone.
    #[must_use]
    pub fn without(self, session: SessionKey) -> Option<Self> {
        match self {
            Self::Pane { session: shown } if shown == session => None,
            Self::Split { axis, ratio, first, second } => {
                match (first.without(session), second.without(session)) {
                    (Some(first), Some(second)) => Some(Self::Split {
                        axis,
                        ratio,
                        first: Box::new(first),
                        second: Box::new(second),
                    }),
                    (Some(only), None) | (None, Some(only)) => Some(only),
                    (None, None) => None,
                }
            }
            pane @ Self::Pane { .. } => Some(pane),
        }
    }

    /// Sets the ratio of split number `index` (pre-order: a split, then its first child's splits,
    /// then its second's); `false` when there is no such split or `ratio` is outside 1..=999.
    pub fn set_ratio(&mut self, index: usize, ratio: u16) -> bool {
        if !(1..RATIO_SCALE).contains(&ratio) {
            return false;
        }
        let mut seen = 0;
        match self.split_mut(index, &mut seen) {
            Some(Self::Split { ratio: old, .. }) => {
                *old = ratio;
                true
            }
            _ => false,
        }
    }

    /// The ratio of split number `index` (pre-order), if any.
    pub fn ratio(&self, index: usize) -> Option<u16> {
        let mut seen = 0;
        match self.split_ref(index, &mut seen) {
            Some(Self::Split { ratio, .. }) => Some(*ratio),
            _ => None,
        }
    }

    /// Shares the space evenly (`docs/09` §4: double-click a divider to equalize): along each
    /// run of splits of one axis, every pane gets the same size.
    pub fn equalize(&mut self) {
        if let Self::Split { axis, ratio, first, second } = self {
            let (before, after) = (first.panes_along(*axis), second.panes_along(*axis));
            let total = u64::from(before).saturating_add(u64::from(after)).max(1);
            let share = u64::from(before).saturating_mul(u64::from(RATIO_SCALE)) / total;
            let max = u64::from(RATIO_SCALE - 1);
            *ratio = u16::try_from(share.clamp(1, max)).unwrap_or(HALF);
            first.equalize();
            second.equalize();
        }
    }

    /// How many panes share the space along `axis` (splits across it count as one).
    fn panes_along(&self, axis: Axis) -> u32 {
        match self {
            Self::Split { axis: own, first, second, .. } if *own == axis => {
                first.panes_along(axis).saturating_add(second.panes_along(axis))
            }
            Self::Pane { .. } | Self::Split { .. } => 1,
        }
    }

    /// The node of the pane of `session`.
    fn pane_mut(&mut self, session: SessionKey) -> Option<&mut Self> {
        match self {
            Self::Pane { session: shown } if *shown == session => Some(self),
            Self::Pane { .. } => None,
            Self::Split { first, second, .. } => {
                if first.contains(session) {
                    first.pane_mut(session)
                } else {
                    second.pane_mut(session)
                }
            }
        }
    }

    /// Split number `index` in pre-order, counting from `seen`.
    fn split_mut(&mut self, index: usize, seen: &mut usize) -> Option<&mut Self> {
        if !matches!(self, Self::Split { .. }) {
            return None;
        }
        if *seen == index {
            return Some(self);
        }
        *seen = seen.saturating_add(1);
        let Self::Split { first, second, .. } = self else { return None };
        if first.splits() > index.saturating_sub(*seen) {
            first.split_mut(index, seen)
        } else {
            *seen = seen.saturating_add(first.splits());
            second.split_mut(index, seen)
        }
    }

    fn split_ref(&self, index: usize, seen: &mut usize) -> Option<&Self> {
        let Self::Split { first, second, .. } = self else { return None };
        if *seen == index {
            return Some(self);
        }
        *seen = seen.saturating_add(1);
        if first.splits() > index.saturating_sub(*seen) {
            first.split_ref(index, seen)
        } else {
            *seen = seen.saturating_add(first.splits());
            second.split_ref(index, seen)
        }
    }

    /// How many splits the tree holds.
    pub fn splits(&self) -> usize {
        match self {
            Self::Pane { .. } => 0,
            Self::Split { first, second, .. } => {
                first.splits().saturating_add(second.splits()).saturating_add(1)
            }
        }
    }
}

#[cfg(test)]
mod tests;
