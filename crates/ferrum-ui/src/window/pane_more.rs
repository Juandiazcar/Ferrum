//! The `…` of a pane (`docs/09` §4, Q-60), which opens its session's menu: at the top right of the
//! pane under the pointer, and of a zoomed one always, so the way back is on screen. It lies over
//! the text and takes no cell from it, and what is done on it is not the program's.

use ferrum_proto::SessionId;
use ferrum_render::Rect;

use super::WindowView;
use crate::action::{Action, Command};
use crate::geometry::Point;
use crate::terminal::TerminalView;
use crate::tokens;
use crate::widgets::ended::EndedCard;
use crate::widgets::sidebar::SidebarRow;
use crate::widgets::{Click, PointerButton};

impl WindowView {
    /// The `…` on screen: its session and where it is.
    pub(super) fn more_button(&self) -> Option<(SessionId, Rect)> {
        let session = self.panes.zoomed().or(self.pane_state.over)?;
        Some((session, self.more_rect(session)?))
    }

    /// Where the `…` of the pane of `session` goes: left of the scrollbar, below an open search
    /// bar. `None` where it does not fit or would lie over a card, its panel or a chip (its shortcut stays).
    fn more_rect(&self, session: SessionId) -> Option<Rect> {
        let pane = self.panes.geometry.frame_of(session)?.rect;
        let (scale, chrome) = (self.spec.scale, &self.settings.chrome);
        let side = scale.px(u32::from(chrome.button_height.get()));
        let step = scale.px(tokens::SPACING);
        let margin = step.saturating_add(scale.px(u32::from(chrome.scrollbar_width.get())));
        let x = pane.right().saturating_sub(margin.saturating_add(side));
        let mut rect = Rect::new(x, pane.y.saturating_add(step), side, side);
        let touches = |rect: Rect, other: Rect| !rect.intersect(&other).is_empty();
        if let Some(search) = self.search_area().filter(|area| touches(rect, *area)) {
            rect.y = search.bottom().saturating_add(step);
        }
        let chip = self.panes.view(session).and_then(TerminalView::chip);
        let panel = self.ended_details().map(|(_, details)| details.rect);
        let cards = self.ended.shown().map(EndedCard::rect);
        let mut others = chip.into_iter().chain(panel).chain(cards);
        let is_free = others.all(|other| !touches(rect, other));
        (is_free && rect.intersect(&pane) == rect).then_some(rect)
    }

    /// Whether `point` is on the `…`, with nothing over it and no button held.
    pub(super) fn is_on_more(&self, point: Point) -> bool {
        self.layers.overlay.is_none()
            && self.capture.is_none()
            && self.set_aside.card.as_ref().is_none_or(|card| !point.is_in(card.rect()))
            && self.more_button().is_some_and(|(_, rect)| point.is_in(rect))
    }

    /// The pointer moved to `point`, or left; `true` when it is on the `…`, which then waits to
    /// show its tooltip. Nothing changes under an overlay or during a drag.
    pub(super) fn hover_more(&mut self, point: Option<Point>, out: &mut Vec<Action>) -> bool {
        if self.layers.overlay.is_some() || self.capture.is_some() {
            return false;
        }
        let over = point.and_then(|point| self.pane_at(point));
        let mut changed = std::mem::replace(&mut self.pane_state.over, over) != over;
        let is_on = point.is_some_and(|point| self.is_on_more(point));
        if std::mem::replace(&mut self.pane_state.is_on_more, is_on) != is_on {
            changed = true;
            self.hide_tooltip();
            if let Some((session, _)) = self.more_button().filter(|_| is_on) {
                self.layers.tooltip_pending = Some(session);
                out.push(Action::StartTimer(self.settings.tooltip_delay));
            }
        }
        if changed {
            out.push(Action::Redraw);
        }
        is_on
    }

    /// A press on the `…`; `false` elsewhere. The other buttons do nothing there.
    pub(super) fn more_pressed(&mut self, click: Click, out: &mut Vec<Action>) -> bool {
        if !self.is_on_more(click.point) {
            return false;
        }
        if let Some((session, _)) =
            self.more_button().filter(|_| click.button == PointerButton::Left)
        {
            self.open_session_menu(session);
            out.push(Action::Redraw);
        }
        true
    }

    /// Opens the menu of `session` where its pane's `…` is, else at the pane's corner.
    pub(super) fn open_session_menu(&mut self, session: SessionId) {
        let Some(frame) = self.panes.geometry.frame_of(session) else { return };
        let corner = Point::new(frame.rect.right(), frame.rect.y);
        let below = |rect: Rect| Point::new(rect.x, rect.bottom());
        let anchor = self.more_rect(session).map_or(corner, below);
        let Some((project, _)) = self.model.session(session) else { return };
        let sessions = self.model.projects.get(project).map(|project| &project.sessions);
        let index = sessions.and_then(|all| all.iter().position(|entry| entry.id == session));
        if let Some(index) = index {
            self.open_menu(SidebarRow::Session(project, index), anchor);
        }
    }

    /// The tooltip of the `…`: what it opens, and its shortcut.
    pub(super) fn more_tooltip(&self) -> Option<(Vec<String>, Point)> {
        let (_, rect) = self.more_button().filter(|_| self.pane_state.is_on_more)?;
        let title = Command::SessionMenu.info().map(|info| info.title.to_owned());
        let keys = self.keymap.text_of(Command::SessionMenu, self.platform);
        let lines = title.into_iter().chain(keys).collect();
        Some((lines, Point::new(rect.x, rect.bottom())))
    }
}
