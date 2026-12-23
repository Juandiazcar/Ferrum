//! The tooltip of a session of the sidebar: its delay, and when it goes (`docs/09` §3).

use super::WindowView;
use crate::action::Action;
use crate::geometry::Point;
use crate::widgets::sidebar::SidebarRow;
use crate::widgets::tooltip::Tooltip;

impl WindowView {
    /// The timer of [`Action::StartTimer`] fired, `now` being seconds since the Unix epoch:
    /// shows the tooltip of the session the pointer still rests on; `true` when a frame is
    /// needed.
    pub fn timer(&mut self, now: u64) -> bool {
        let Some(session) = self.layers.tooltip_pending.take() else { return false };
        let Some(SidebarRow::Session(project, index)) = self.sidebar.hovered() else {
            return false;
        };
        let Some(entry) = self.model.projects.get(project).and_then(|p| p.sessions.get(index))
        else {
            return false;
        };
        if entry.id != session || self.layers.overlay.is_some() {
            return false;
        }
        let place = self.sidebar_place();
        let Some(row) =
            self.sidebar.rect_of(&self.model, place, SidebarRow::Session(project, index))
        else {
            return false;
        };
        let tooltip = Tooltip::new(entry, Point::new(row.right(), row.y), now);
        let rect = tooltip.rect(self.overlay_frame().area, self.spec.scale, &self.text);
        self.layers.tooltip = Some((tooltip, rect));
        true
    }

    /// The hovered sidebar row changed: the tooltip goes, and a session item arms its delay.
    pub(super) fn hover_tooltip(&mut self, row: Option<SidebarRow>, out: &mut Vec<Action>) {
        self.hide_tooltip();
        let session = match row {
            Some(SidebarRow::Session(project, index)) => {
                self.model.projects.get(project).and_then(|p| p.sessions.get(index)).map(|s| s.id)
            }
            _ => None,
        };
        self.layers.tooltip_pending = session;
        if session.is_some() {
            out.push(Action::StartTimer(self.settings.tooltip_delay));
        }
    }

    pub(super) fn hide_tooltip(&mut self) {
        self.layers.tooltip_pending = None;
        if self.layers.tooltip.take().is_some() {
            self.layers.repaint_all = true;
        }
    }
}
