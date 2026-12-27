//! The sidebar (`FR-UI-001`, `docs/09` §1–2): the *PROJECTS* header, each project as a
//! collapsible group (disclosure arrow, color chip, icon, name, session count, the `…` menu
//! button on hover) with its sessions as items (status dot, name), and the *New project*
//! button; *Settings* is at the bottom. Collapsed to the 48 px icon rail it shows the project
//! chips and the icons of the buttons.
//!
//! Interaction: a click toggles a group or focuses a session; a double-click renames in place
//! (`rename`); a press that moves past the drag threshold drags a header (reorder) or a session
//! (reorder or move to another project) with a 2 px accent drop line (`drag`, `FR-UI-003`).
//! Menus, the tooltip and the dialogs are the window's overlays.

mod drag;
mod paint;
mod rename;

use std::time::{Duration, Instant};

use ferrum_config::Chrome;
use ferrum_proto::{ProjectId, SessionId};
use ferrum_render::Rect;

use crate::action::{Action, Command, CursorIcon};
use crate::geometry::{Point, Scale, split_bottom, split_top};
use crate::model::Model;

pub(crate) use rename::RenameTarget;

/// Row density (`appearance.sidebar_density`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum RowDensity {
    /// `appearance.chrome.row_height` rows.
    Comfortable,
    /// `appearance.chrome.row_height_compact` rows.
    Compact,
}

/// One row of the sidebar.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SidebarRow {
    /// The *PROJECTS* header.
    Header,
    /// A project's group header (index in the model's projects).
    Project(usize),
    /// A session item (project index, session index).
    Session(usize, usize),
    /// The *New project* button.
    NewProject,
    /// The *Settings* button at the bottom, there whatever the titlebar and the shortcuts are.
    Settings,
}

/// A press on a row that may become a drag.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
struct Press {
    row: SidebarRow,
    at: Point,
}

/// What a release did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Released {
    /// Nothing (released elsewhere, or a drop with no effect).
    Nothing,
    /// A click on the row.
    Clicked(SidebarRow),
    /// The second click of a double-click on the row.
    DoubleClicked(SidebarRow),
    /// A drag ended.
    Dropped,
}

/// How far a press must move to become a drag, and the double-click time.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Gestures {
    /// Drag threshold in physical pixels.
    pub drag_threshold: u32,
    /// Double-click time.
    pub double_click: Duration,
}

/// Where the sidebar is: its rectangle and its row height, in physical pixels.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Place {
    /// The sidebar's rectangle.
    pub area: Rect,
    /// Row height.
    pub height: u32,
}

/// A release of the left button.
#[derive(Debug, Clone, Copy)]
pub struct Release {
    /// The row under the pointer.
    pub row: Option<SidebarRow>,
    /// When.
    pub at: Instant,
    /// The gesture settings.
    pub gestures: Gestures,
}

/// The sidebar's own state.
#[derive(Debug, Clone, Default, PartialEq, Eq, Hash)]
pub struct Sidebar {
    collapsed: Vec<ProjectId>,
    hovered: Option<SidebarRow>,
    press: Option<Press>,
    drag: Option<drag::Drag>,
    rename: Option<rename::Rename>,
    last_click: Option<(SidebarRow, Instant)>,
    /// The row with keyboard focus, which shows the focus ring (`docs/09` §10).
    focused: Option<SidebarRow>,
    /// The step of the dots of sessions that run a command (`FR-UI-015`).
    beat: Beat,
}

/// The size of the dots that beat.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) enum Beat {
    /// Their own, and at rest.
    #[default]
    Full,
    /// Half of it.
    Small,
}

impl std::hash::Hash for Beat {
    /// Not a part of the sidebar's look: the dots have a damage history of their own, so a step
    /// paints nothing else (`window/paint.rs`).
    fn hash<H: std::hash::Hasher>(&self, _: &mut H) {}
}

impl Sidebar {
    /// Shows the dots of sessions that run a command as `beat`.
    pub(crate) fn set_beat(&mut self, beat: Beat) {
        self.beat = beat;
    }

    /// The step those dots are in.
    pub(crate) fn beat(&self) -> Beat {
        self.beat
    }

    /// The sessions whose dots beat in the expanded sidebar at `place`, with their rows and dots,
    /// drawn at `size`. A dot its row has no room for keeps still.
    pub(crate) fn beating<'a>(
        &'a self,
        model: &'a Model,
        place: Place,
        size: (Scale, &'a Chrome),
    ) -> impl Iterator<Item = (SidebarRow, Rect, Rect)> + 'a {
        let rows = self.rows(model, place.area, place.height);
        rows.filter_map(move |(row, rect)| {
            let SidebarRow::Session(project, session) = row else { return None };
            let entry = model.projects.get(project)?.sessions.get(session)?;
            let dot = paint::dot_rect(size, rect);
            (entry.is_beating() && dot.bottom() <= rect.bottom()).then_some((row, rect, dot))
        })
    }

    /// The rows in order, as `(row, rect)`, for the sidebar rectangle `area` (no allocation:
    /// hit tests run on every pointer move).
    fn rows<'a>(
        &'a self,
        model: &'a Model,
        area: Rect,
        height: u32,
    ) -> impl Iterator<Item = (SidebarRow, Rect)> + 'a {
        let (foot, list) = split_bottom(area, height);
        self.order(model).scan(list, move |rest, row| {
            if row == SidebarRow::Settings {
                return Some((row, foot));
            }
            let (rect, below) = split_top(*rest, height);
            *rest = below;
            Some((row, rect))
        })
    }

    /// The rows that take keyboard focus, in Tab order (top to bottom; not the header).
    pub fn stops<'a>(&'a self, model: &'a Model) -> impl Iterator<Item = SidebarRow> + 'a {
        self.order(model).filter(|row| *row != SidebarRow::Header)
    }

    /// Shows the focus ring on `row` (`None`: nowhere).
    pub fn set_focus(&mut self, row: Option<SidebarRow>) {
        self.focused = row;
    }

    /// The row with keyboard focus.
    pub fn focused_row(&self) -> Option<SidebarRow> {
        self.focused
    }

    /// The rows top to bottom.
    fn order<'a>(&'a self, model: &'a Model) -> impl Iterator<Item = SidebarRow> + 'a {
        let projects = model.projects.iter().enumerate().flat_map(move |(index, project)| {
            let shown =
                if self.collapsed.contains(&project.id) { 0 } else { project.sessions.len() };
            std::iter::once(SidebarRow::Project(index))
                .chain((0..shown).map(move |session| SidebarRow::Session(index, session)))
        });
        std::iter::once(SidebarRow::Header)
            .chain(projects)
            .chain([SidebarRow::NewProject, SidebarRow::Settings])
    }

    /// The row under `point`.
    pub fn hit(&self, model: &Model, area: Rect, height: u32, point: Point) -> Option<SidebarRow> {
        if !point.is_in(area) {
            return None;
        }
        self.rows(model, area, height).find(|(_, rect)| point.is_in(*rect)).map(|(row, _)| row)
    }

    /// The rectangle of `row`.
    pub fn rect_of(&self, model: &Model, place: Place, row: SidebarRow) -> Option<Rect> {
        self.rows(model, place.area, place.height).find(|(r, _)| *r == row).map(|(_, rect)| rect)
    }

    /// Whether `point` is on the `…` menu button of a project's or session's row `rect` (a square at its
    /// right end, `docs/09` §2).
    pub fn on_more(rect: Rect, point: Point) -> bool {
        point.is_in(rect) && point.x >= rect.right().saturating_sub(rect.height)
    }

    /// The pointer moved over `row`; `true` when the look changed.
    pub fn hover(&mut self, row: Option<SidebarRow>, out: &mut Vec<Action>) -> bool {
        let clickable = !matches!(row, None | Some(SidebarRow::Header));
        let changed = self.hovered != row;
        if changed {
            out.push(Action::SetCursor(if clickable {
                CursorIcon::Pointer
            } else {
                CursorIcon::Default
            }));
        }
        self.hovered = row;
        changed
    }

    /// The row the pointer is over.
    pub fn hovered(&self) -> Option<SidebarRow> {
        self.hovered
    }

    /// The left button went down on `row` at `at`: it shows pressed until the release, and may
    /// become a drag.
    pub fn press(&mut self, row: SidebarRow, at: Point) {
        self.press = (row != SidebarRow::Header).then_some(Press { row, at });
    }

    /// The pointer moved to `point` with the button down; `true` when the look changed.
    pub fn drag_to(&mut self, model: &Model, point: Point, gestures: Gestures) -> bool {
        let Some(press) = self.press else { return false };
        if self.drag.is_none() {
            let moved = press.at.x.abs_diff(point.x).max(press.at.y.abs_diff(point.y));
            if moved < gestures.drag_threshold || !drag::can_drag(model, press.row) {
                return false;
            }
        }
        let next = Some(drag::Drag { source: press.row, point });
        let changed = self.drag != next;
        self.drag = next;
        changed
    }

    /// The session being dragged, if a session item is (`docs/09` §2: it may be dropped on a
    /// pane).
    pub fn dragged_session(&self, model: &Model) -> Option<SessionId> {
        let SidebarRow::Session(project, index) = self.drag?.source else { return None };
        model.projects.get(project)?.sessions.get(index).map(|session| session.id)
    }

    /// Whether a drag is under way.
    pub fn is_dragging(&self) -> bool {
        self.drag.is_some()
    }

    /// The left button went up over `row` at `click`: a drop, a click or a double-click.
    pub fn release(
        &mut self,
        model: &Model,
        place: Place,
        release: Release,
        out: &mut Vec<Action>,
    ) -> Released {
        let press = self.press.take();
        if let Some(dragged) = self.drag.take() {
            out.extend(drag::drop_action(self, model, place, dragged));
            return Released::Dropped;
        }
        let Some(row) = release.row.filter(|row| press.map(|p| p.row) == Some(*row)) else {
            return Released::Nothing;
        };
        let double = self.last_click.is_some_and(|(last, when)| {
            last == row
                && release.at.saturating_duration_since(when) <= release.gestures.double_click
        });
        if double {
            self.last_click = None;
            if let SidebarRow::Project(index) = row {
                // The pair's first click toggled the group: a double-click only renames.
                self.toggle_collapsed(model, index);
            }
            return Released::DoubleClicked(row);
        }
        self.last_click = Some((row, release.at));
        self.click(model, row, out);
        Released::Clicked(row)
    }

    /// Collapses or expands project `index`; `false` when there is none.
    fn toggle_collapsed(&mut self, model: &Model, index: usize) -> bool {
        let Some(project) = model.projects.get(index) else { return false };
        if let Some(at) = self.collapsed.iter().position(|id| *id == project.id) {
            self.collapsed.swap_remove(at);
        } else {
            self.collapsed.push(project.id);
        }
        true
    }

    /// A left click on `row`.
    pub fn click(&mut self, model: &Model, row: SidebarRow, out: &mut Vec<Action>) {
        match row {
            SidebarRow::Project(index) => {
                if self.toggle_collapsed(model, index) {
                    out.push(Action::Redraw);
                }
            }
            SidebarRow::Session(project, session) => {
                let entry = model.projects.get(project).and_then(|p| p.sessions.get(session));
                if let Some(entry) = entry {
                    out.push(Action::FocusSession(entry.id));
                }
            }
            SidebarRow::NewProject => out.push(Action::Command(Command::NewProject)),
            SidebarRow::Settings => out.push(Action::Command(Command::Settings)),
            SidebarRow::Header => {}
        }
    }

    /// Cancels a press or drag in progress (the pointer was captured elsewhere).
    pub fn cancel_press(&mut self) {
        (self.press, self.drag) = (None, None);
    }
}

/// Row height of `density` in physical pixels (`appearance.chrome.row_height`,
/// `row_height_compact`).
pub fn row_height(density: RowDensity, metrics: &Chrome, scale: Scale) -> u32 {
    scale.px(u32::from(match density {
        RowDensity::Comfortable => metrics.row_height.get(),
        RowDensity::Compact => metrics.row_height_compact.get(),
    }))
}

#[cfg(test)]
mod tests;
