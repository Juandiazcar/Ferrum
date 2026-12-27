//! The tooltip of a session of the sidebar and of the `…` of a pane: its delay, and when it goes (`docs/09` §3).

use ferrum_proto::SessionId;

use super::WindowView;
use crate::action::Action;
use crate::geometry::Point;
use crate::widgets::sidebar::SidebarRow;
use crate::widgets::tooltip::Tooltip;

impl WindowView {
    /// The timer of [`Action::StartTimer`] fired, `now` being seconds since the Unix epoch:
    /// shows the tooltip of the session, or of the `…` of a pane, the pointer still rests on; `true` when a frame is
    /// needed.
    pub fn timer(&mut self, now: u64) -> bool {
        let Some(session) = self.layers.tooltip_pending.take() else { return false };
        if self.layers.overlay.is_some() {
            return false;
        }
        let tooltip = match self.more_tooltip() {
            Some((lines, anchor)) => Tooltip::of(lines, anchor),
            None => match self.session_tooltip(session, now) {
                Some(tooltip) => tooltip,
                None => return false,
            },
        };
        let rect = tooltip.rect(self.overlay_frame().area, self.spec.scale, &self.text);
        self.layers.tooltip = Some((tooltip, rect));
        true
    }

    /// The tooltip of `session`, while the pointer is on its item of the sidebar.
    fn session_tooltip(&self, session: SessionId, now: u64) -> Option<Tooltip> {
        let Some(SidebarRow::Session(project, index)) = self.sidebar.hovered() else {
            return None;
        };
        let entry = self.model.projects.get(project)?.sessions.get(index)?;
        let row = SidebarRow::Session(project, index);
        let row = self.sidebar.rect_of(&self.model, self.sidebar_place(), row)?;
        (entry.id == session).then(|| Tooltip::new(entry, Point::new(row.right(), row.y), now))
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
