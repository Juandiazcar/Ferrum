//! Sidebar events of the window: presses (click, drag, the `…` and right-click menus,
//! middle-click to close), releases (drop, double-click to rename) and the end of a rename by a
//! press elsewhere (`docs/09` §2).

use ferrum_proto::{ProjectId, SessionId};

use super::focus::FocusStop;
use super::{Capture, Notice, WindowView, known_limits};
use crate::action::{Action, Command, Direction};
use crate::geometry::Point;
use crate::input::KeyEvent;
use crate::layout::{Platform, SidebarMode};
use crate::widgets::sidebar::{Gestures, Release, Released, RenameTarget, Sidebar, SidebarRow};
use crate::widgets::{Click, PointerButton};

impl WindowView {
    pub(super) fn gestures(&self) -> Gestures {
        let drag_threshold = self.spec.scale.px(self.settings.drag_threshold);
        Gestures { drag_threshold, double_click: self.settings.double_click }
    }

    /// A press on a sidebar row: the left button presses (a click, a double-click or a drag)
    /// or opens a row's `…` menu (the rail shows none); the right one opens a row's menu; the
    /// middle one closes a session (`docs/09` §2).
    pub(super) fn sidebar_pressed(&mut self, row: SidebarRow, click: Click, out: &mut Vec<Action>) {
        let place = self.sidebar_place();
        let rect = self.sidebar.rect_of(&self.model, place, row).unwrap_or_default();
        let has_more = self.spec.sidebar != SidebarMode::Rail;
        match (click.button, row) {
            (PointerButton::Left, SidebarRow::Project(_) | SidebarRow::Session(..))
                if has_more && Sidebar::on_more(rect, click.point) =>
            {
                self.open_menu(row, Point::new(rect.right(), rect.bottom()));
            }
            (PointerButton::Left, _) => {
                self.capture = Some(Capture::Sidebar);
                self.sidebar.press(row, click.point);
            }
            (PointerButton::Right, SidebarRow::Project(_) | SidebarRow::Session(..)) => {
                self.open_menu(row, click.point);
            }
            (PointerButton::Middle, SidebarRow::Session(project, index)) => {
                let entry = self.model.projects.get(project).and_then(|p| p.sessions.get(index));
                out.extend(entry.map(|entry| Action::CloseSession(entry.id)));
            }
            _ => return,
        }
        out.push(Action::Redraw);
    }

    pub(super) fn sidebar_released(&mut self, click: Click, out: &mut Vec<Action>) {
        if let Some((session, target, placement)) = self.pane_state.drop.take() {
            // Dropped on a pane (`docs/09` §2, §4): the sidebar's own drop does not happen.
            self.cancel_sidebar_press();
            let to = self.model.projects.iter().find(|p| p.sessions.iter().any(|s| s.id == target));
            let to = to.map(|project| project.id);
            if !to.is_some_and(|project| self.refuse_move(session, project)) {
                out.push(Action::PlacePane { session, target, placement });
            }
            out.push(Action::Redraw);
            return;
        }
        let place = self.sidebar_place();
        let row = self.sidebar.hit(&self.model, place.area, place.height, click.point);
        let release = Release { row, at: click.at, gestures: self.gestures() };
        let before = out.len();
        if let Released::DoubleClicked(row) = self.sidebar.release(&self.model, place, release, out)
        {
            let _renaming = self.start_rename(row);
        }
        if let Some(&Action::MoveSession { session, project, .. }) = out.get(before)
            && self.refuse_move(session, project)
        {
            out.truncate(before);
        }
        out.push(Action::Redraw);
    }

    /// Whether the daemon would refuse `session`, of another project, in `project`, which has as
    /// many sessions as it may: it has no answer for that, so the window says it.
    fn refuse_move(&mut self, session: SessionId, project: ProjectId) -> bool {
        let most = known_limits(self.settings.limits, self.minor).max_sessions.get();
        let target = self.model.projects.iter().find(|p| p.id == project);
        let is_full = target.is_some_and(|target| {
            target.sessions.len() >= usize::from(most)
                && target.sessions.iter().all(|s| s.id != session)
        });
        if is_full {
            self.notify(&Notice::ProjectFull(most));
        }
        is_full
    }

    /// A press outside the row being renamed keeps the new name (`docs/09` §2).
    pub(super) fn end_rename_outside(&mut self, point: Point, out: &mut Vec<Action>) {
        if self.sidebar.renaming().is_none() {
            return;
        }
        let place = self.sidebar_place();
        let row = self.sidebar.hit(&self.model, place.area, place.height, point);
        let renamed = row.and_then(|row| match (row, self.sidebar.renaming()) {
            (SidebarRow::Project(i), Some((RenameTarget::Project(id), _))) => {
                self.model.projects.get(i).map(|p| p.id == id)
            }
            (SidebarRow::Session(p, s), Some((RenameTarget::Session(id), _))) => {
                self.model.projects.get(p).and_then(|p| p.sessions.get(s)).map(|s| s.id == id)
            }
            _ => None,
        });
        if renamed != Some(true) {
            self.sidebar.finish_rename(out);
            out.push(Action::Redraw);
        }
    }

    /// The pointer moved while the left button is down on the sidebar: a drag; `true` while one
    /// is under way.
    pub(super) fn sidebar_dragged(&mut self, point: Point, out: &mut Vec<Action>) -> bool {
        if self.capture != Some(Capture::Sidebar) {
            return false;
        }
        if self.sidebar.drag_to(&self.model, point, self.gestures()) {
            out.push(Action::Redraw);
        }
        self.drag_over_panes(point, out);
        self.sidebar.is_dragging()
    }

    /// Cancels a sidebar press or drag (an overlay opened, or the drag ended on a pane): a pane
    /// drop it showed goes with it, and what the drop zone covered is repainted.
    pub(super) fn cancel_sidebar_press(&mut self) {
        self.sidebar.cancel_press();
        if self.pane_state.drop.take().is_some() {
            self.layers.repaint_all = true;
        }
    }

    /// A press while an overlay is open goes to it (`true`); otherwise the tooltip goes and a
    /// rename ends unless the press is on its row.
    pub(super) fn pressed_over(&mut self, click: Click, out: &mut Vec<Action>) -> bool {
        if self.layers.overlay.is_some() {
            if click.button == PointerButton::Left {
                let _handled = self.overlay_press(click.point, out);
            }
            return true;
        }
        self.hide_tooltip();
        self.end_rename_outside(click.point, out);
        false
    }

    /// A key while renaming goes to the rename's input; `false` when nothing is renamed.
    pub(super) fn rename_key(&mut self, event: &KeyEvent<'_>, out: &mut Vec<Action>) -> bool {
        if self.sidebar.renaming().is_none() {
            return false;
        }
        let _outcome = self.sidebar.rename_key(event, self.platform, out);
        out.push(Action::Redraw);
        true
    }

    /// The commands the sidebar and its overlays run (`docs/09` §6–7); `false` for others.
    pub(super) fn sidebar_command(&mut self, command: Command, out: &mut Vec<Action>) -> bool {
        match command {
            Command::NewProject => self.open_new_project(),
            Command::QuickSwitch => self.open_quick_switch(),
            Command::CommandPalette => self.open_palette(),
            Command::ExportData => self.open_export(),
            Command::ImportData => self.open_import(),
            Command::RenameSession => self.rename_command(),
            Command::ProjectMenu => self.open_focused_menu(),
            Command::SessionMenu => {
                if let Some(session) = self.model.focused {
                    self.open_session_menu(session);
                }
            }
            Command::MoveItem(direction) => self.move_item(direction, out),
            Command::MoveToProject(direction) => self.move_to_project(direction, out),
            _ => return false,
        }
        out.push(Action::Redraw);
        true
    }

    /// `F2` renames the row with the keyboard (a project or a session), else the active
    /// session (`docs/09` §2, FR-UI-002).
    fn rename_command(&mut self) {
        if let Some(FocusStop::Row(row)) = self.focus {
            let _renaming = self.start_rename(row);
        } else if let Some(session) = self.model.focused {
            self.rename_session(session);
        }
    }

    /// Renames `row` in place; `false` for a row without a name.
    pub(super) fn start_rename(&mut self, row: SidebarRow) -> bool {
        let is_renaming = self.sidebar.start_rename(&self.model, row, self.settings.name_chars);
        self.show_rename(is_renaming)
    }

    /// Renames `session` in its row.
    pub(super) fn rename_session(&mut self, session: SessionId) {
        let chars = self.settings.name_chars;
        let is_renaming = self.sidebar.rename_session(&self.model, session, chars);
        let _shown = self.show_rename(is_renaming);
    }

    /// The rail has no room for a name: it expands for a rename that started, and stays so.
    fn show_rename(&mut self, is_renaming: bool) -> bool {
        if is_renaming && self.spec.sidebar == SidebarMode::Rail {
            self.toggle_sidebar();
        }
        is_renaming
    }

    /// The focused project or session one place up or down (the keyboard's drag, FR-UI-003);
    /// the keyboard follows it.
    fn move_item(&mut self, direction: Direction, out: &mut Vec<Action>) {
        let Some(FocusStop::Row(row)) = self.focus else { return };
        let up = direction == Direction::Up;
        let next = |at: usize, len: usize| {
            if up { at.checked_sub(1) } else { Some(at + 1).filter(|to| *to < len) }
        };
        let index = |to: usize| u32::try_from(to).unwrap_or(u32::MAX);
        match row {
            SidebarRow::Project(at) => {
                let Some(to) = next(at, self.model.projects.len()) else { return };
                let Some(project) = self.model.projects.get(at).map(|p| p.id) else { return };
                out.push(Action::ReorderProject { project, index: index(to) });
                self.set_focus(Some(FocusStop::Row(SidebarRow::Project(to))));
            }
            SidebarRow::Session(project_at, at) => {
                let Some(project) = self.model.projects.get(project_at) else { return };
                let Some(to) = next(at, project.sessions.len()) else { return };
                let Some(session) = project.sessions.get(at).map(|s| s.id) else { return };
                out.push(Action::MoveSession { session, project: project.id, index: index(to) });
                self.set_focus(Some(FocusStop::Row(SidebarRow::Session(project_at, to))));
            }
            SidebarRow::Header | SidebarRow::NewProject | SidebarRow::Settings => {}
        }
    }

    /// The focused session to the end of the previous (`Left`) or next project.
    fn move_to_project(&mut self, direction: Direction, out: &mut Vec<Action>) {
        let Some(FocusStop::Row(SidebarRow::Session(from, at))) = self.focus else { return };
        let to = if direction == Direction::Left { from.checked_sub(1) } else { Some(from + 1) };
        let Some((to, target)) = to.and_then(|to| self.model.projects.get(to).map(|p| (to, p)))
        else {
            return;
        };
        let Some(session) = self.model.projects.get(from).and_then(|p| p.sessions.get(at)) else {
            return;
        };
        let end = target.sessions.len();
        let index = u32::try_from(end).unwrap_or(u32::MAX);
        let (session, project) = (session.id, target.id);
        if self.refuse_move(session, project) {
            return;
        }
        out.push(Action::MoveSession { session, project, index });
        self.set_focus(Some(FocusStop::Row(SidebarRow::Session(to, end))));
    }

    /// macOS: Enter on a focused project or session renames it in place (`docs/09` §7 *Rename
    /// session*: "Enter (on focused sidebar item)"); `false` elsewhere.
    pub(super) fn rename_focused_row(&mut self) -> bool {
        if self.platform != Platform::Mac {
            return false;
        }
        self.sidebar.focused_row().is_some_and(|row| self.start_rename(row))
    }
}
