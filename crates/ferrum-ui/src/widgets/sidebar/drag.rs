//! Dragging sidebar items (`FR-UI-003`, `docs/09` §2): a project header moves among the
//! projects; a session moves among the sessions of its project or into another project. While
//! the pointer moves, [`drop_at`] says where the item would land and where the 2 px accent line
//! goes; on release [`drop_action`] says what to ask the daemon, nothing when the item would
//! stay where it is.

use crate::action::Action;
use crate::geometry::Point;
use crate::model::Model;

use super::{Place, Sidebar, SidebarRow};

/// A drag under way: what is dragged and where the pointer is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(super) struct Drag {
    pub(super) source: SidebarRow,
    pub(super) point: Point,
}

/// Where a dragged item would land, and the `y` of the drop line.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Drop {
    /// Before the project of index `slot` (`slot` = count: after the last).
    Project { slot: usize, line_y: u32 },
    /// At position `slot` of project `project`'s sessions, before the move.
    Session { project: usize, slot: usize, line_y: u32 },
}

impl Drop {
    pub(super) fn line_y(self) -> u32 {
        match self {
            Self::Project { line_y, .. } | Self::Session { line_y, .. } => line_y,
        }
    }
}

/// Whether `row` can be dragged: project headers and session items.
pub(super) fn can_drag(model: &Model, row: SidebarRow) -> bool {
    match row {
        SidebarRow::Project(index) => index < model.projects.len(),
        SidebarRow::Session(project, session) => {
            model.projects.get(project).is_some_and(|p| session < p.sessions.len())
        }
        SidebarRow::Header | SidebarRow::NewProject | SidebarRow::Settings => false,
    }
}

/// Where `drag` would land.
pub(super) fn drop_at(sidebar: &Sidebar, model: &Model, place: Place, drag: Drag) -> Option<Drop> {
    match drag.source {
        SidebarRow::Project(_) => Some(project_drop(sidebar, model, place, drag.point)),
        SidebarRow::Session(..) => session_drop(sidebar, model, place, drag.point),
        SidebarRow::Header | SidebarRow::NewProject | SidebarRow::Settings => None,
    }
}

/// Before the first header whose upper half is below the pointer, else after the last project.
fn project_drop(sidebar: &Sidebar, model: &Model, place: Place, point: Point) -> Drop {
    let mut end = place.area.y;
    for (row, rect) in sidebar.rows(model, place.area, place.height) {
        match row {
            SidebarRow::Project(slot) if point.y < rect.y.saturating_add(rect.height / 2) => {
                return Drop::Project { slot, line_y: rect.y };
            }
            SidebarRow::NewProject => end = rect.y,
            _ => {}
        }
    }
    Drop::Project { slot: model.projects.len(), line_y: end }
}

/// Above or below the session item under the pointer, or first in the project whose header is
/// under it.
fn session_drop(sidebar: &Sidebar, model: &Model, place: Place, point: Point) -> Option<Drop> {
    let (row, rect) = sidebar
        .rows(model, place.area, place.height)
        .find(|(_, rect)| point.y >= rect.y && point.y < rect.bottom())?;
    let upper = point.y < rect.y.saturating_add(rect.height / 2);
    match row {
        SidebarRow::Session(project, session) if upper => {
            Some(Drop::Session { project, slot: session, line_y: rect.y })
        }
        SidebarRow::Session(project, session) => {
            Some(Drop::Session { project, slot: session.saturating_add(1), line_y: rect.bottom() })
        }
        SidebarRow::Project(project) => {
            Some(Drop::Session { project, slot: 0, line_y: rect.bottom() })
        }
        SidebarRow::Header | SidebarRow::NewProject | SidebarRow::Settings => None,
    }
}

/// What to ask the daemon when `drag` is released.
pub(super) fn drop_action(
    sidebar: &Sidebar,
    model: &Model,
    place: Place,
    drag: Drag,
) -> Option<Action> {
    let drop = drop_at(sidebar, model, place, drag)?;
    match (drag.source, drop) {
        (SidebarRow::Project(from), Drop::Project { slot, .. }) => {
            let to = if slot > from { slot - 1 } else { slot };
            let project = model.projects.get(from)?.id;
            (to != from).then(|| Action::ReorderProject { project, index: index(to) })
        }
        (SidebarRow::Session(from_project, from), Drop::Session { project, slot, .. }) => {
            let session = model.projects.get(from_project)?.sessions.get(from)?.id;
            let target = model.projects.get(project)?.id;
            let same = project == from_project;
            let to = if same && slot > from { slot - 1 } else { slot };
            (!same || to != from).then(|| Action::MoveSession {
                session,
                project: target,
                index: index(to),
            })
        }
        _ => None,
    }
}

/// A position on the wire (lists are far shorter than `u32::MAX`).
fn index(position: usize) -> u32 {
    u32::try_from(position).unwrap_or(u32::MAX)
}
