//! The room below the rows of a pane whose session has no program (`docs/09` §12): its card goes
//! there, so it never covers what the program left, and the rows above are dimmed.

use ferrum_proto::SessionId;
use ferrum_render::Rect;

use super::{Pane, Panes};
use crate::geometry::{inset, split_bottom};
use crate::layout::panes::Sizes;
use crate::terminal::Resolver;

impl Pane {
    /// Its colors are those of `resolver`: the next layout attaches it again.
    pub(super) fn recolor(&mut self, resolver: &Resolver) {
        let resolver = resolver.clone();
        let is_ended = self.footer_height.is_some();
        self.view.set_resolver(if is_ended { resolver.ended() } else { resolver });
        self.attached = false;
    }

    /// Takes the room of its card off `area`; the rest is for the rows.
    pub(super) fn take_footer(&mut self, area: Rect) -> Rect {
        let height = self.footer_height.unwrap_or(0).min(area.height);
        let (footer, rows) = split_bottom(area, height);
        self.footer = footer;
        rows
    }
}

impl Panes {
    /// The panes of the sessions `height_of` knows, whose program ended, are dimmed and leave the
    /// height it gives for their rectangle in `area` below their rows; `true` when one changed.
    pub(crate) fn set_footers(
        &mut self,
        (area, sizes, border): (Rect, Sizes, u32),
        height_of: impl Fn(SessionId, Rect) -> Option<u32>,
    ) -> bool {
        self.place(area, sizes);
        let mut has_changed = false;
        for pane in &mut self.list {
            let frame = self.geometry.frame_of(pane.session);
            let room = frame.map_or(Rect::default(), |frame| inset(frame.rect, border, border));
            let height = height_of(pane.session, room);
            let before = std::mem::replace(&mut pane.footer_height, height);
            has_changed |= before != height;
            if before.is_some() != height.is_some() {
                pane.recolor(&self.resolver);
            }
        }
        has_changed
    }

    /// Where the card of `session` is: below its pane's rows.
    pub(crate) fn footer_of(&self, session: SessionId) -> Rect {
        let pane = self.list.iter().find(|pane| pane.session == session && pane.shown);
        pane.map_or(Rect::default(), |pane| pane.footer)
    }
}
