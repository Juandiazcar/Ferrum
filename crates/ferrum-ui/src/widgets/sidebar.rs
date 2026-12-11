//! The sidebar (`FR-UI-001`, `docs/09` §1–2): the *PROJECTS* header, each project as a
//! collapsible group (disclosure arrow, color chip, name, session count) with its sessions as
//! items (status dot, name), and the *New project* button; collapsed to the 48 px icon rail it
//! shows the project chips only. Renaming, drag and drop and menus arrive with WP-09.

use ferrum_config::Chrome;
use ferrum_proto::ProjectId;
use ferrum_render::Rect;

use crate::action::{Action, Command, CursorIcon};
use crate::draw::{Canvas, TextSize, TextStyleSpec};
use crate::geometry::{Point, Scale, split_top};
use crate::icons::{self, Disclosure};
use crate::layout::SidebarMode;
use crate::model::{Model, SessionState};
use crate::strings;
use crate::theme::blend;
use crate::tokens;

/// Row density (`appearance.sidebar_density`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum RowDensity {
    /// `appearance.chrome.row_height` rows.
    Comfortable,
    /// `appearance.chrome.row_height_compact` rows.
    Compact,
}

/// The rail shows a project's chip at this many times the status dot, so it reads as the
/// project's icon (`docs/09` §1: "icon rail").
const RAIL_CHIP_DOTS: u32 = 2;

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
}

/// The sidebar's own state.
#[derive(Debug, Clone, Default, PartialEq, Eq, Hash)]
pub struct Sidebar {
    collapsed: Vec<ProjectId>,
    hovered: Option<SidebarRow>,
    pressed: Option<SidebarRow>,
    /// The row with keyboard focus, which shows the focus ring (`docs/09` §10).
    focused: Option<SidebarRow>,
}

impl Sidebar {
    /// The rows in order, as `(row, rect)`, for the sidebar rectangle `area` (no allocation:
    /// hit tests run on every pointer move).
    fn rows<'a>(
        &'a self,
        model: &'a Model,
        area: Rect,
        height: u32,
    ) -> impl Iterator<Item = (SidebarRow, Rect)> + 'a {
        self.order(model).scan(area, move |rest, row| {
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
            .chain(std::iter::once(SidebarRow::NewProject))
    }

    /// The row under `point`.
    pub fn hit(&self, model: &Model, area: Rect, height: u32, point: Point) -> Option<SidebarRow> {
        if !point.is_in(area) {
            return None;
        }
        self.rows(model, area, height).find(|(_, rect)| point.is_in(*rect)).map(|(row, _)| row)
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

    /// The left button went down on `row`: it shows pressed until the release.
    pub fn press(&mut self, row: SidebarRow) {
        self.pressed = (row != SidebarRow::Header).then_some(row);
    }

    /// The left button went up over `row`: a row pressed and released over itself acts.
    pub fn release(&mut self, model: &Model, row: Option<SidebarRow>, out: &mut Vec<Action>) {
        let pressed = self.pressed.take();
        if let Some(row) = row.filter(|row| pressed == Some(*row)) {
            self.click(model, row, out);
        }
    }

    /// A left click on `row`.
    pub fn click(&mut self, model: &Model, row: SidebarRow, out: &mut Vec<Action>) {
        match row {
            SidebarRow::Project(index) => {
                if let Some(project) = model.projects.get(index) {
                    if let Some(at) = self.collapsed.iter().position(|id| *id == project.id) {
                        self.collapsed.swap_remove(at);
                    } else {
                        self.collapsed.push(project.id);
                    }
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
            SidebarRow::Header => {}
        }
    }

    /// Paints the sidebar into `area`.
    pub fn paint(
        &self,
        canvas: &mut Canvas<'_, '_>,
        area: Rect,
        model: &Model,
        look: (SidebarMode, u32),
    ) {
        let (mode, height) = look;
        let chrome = canvas.theme.chrome;
        canvas.fill(area, chrome.chrome_bg);
        let hairline = canvas.scale.line(1);
        canvas.fill(
            Rect { x: area.right().saturating_sub(hairline), width: hairline, ..area },
            chrome.border,
        );
        let inner = Rect { width: area.width.saturating_sub(hairline), ..area };
        let metrics = canvas.metrics;
        for (row, rect) in self.rows(model, inner, height) {
            if self.pressed == Some(row) {
                let tint = metrics.selected_tint.get();
                canvas.fill(rect, blend(chrome.accent, chrome.chrome_bg, tint));
            } else if self.hovered == Some(row) && row != SidebarRow::Header {
                let tint = metrics.row_hover_tint.get();
                canvas.fill(rect, blend(chrome.text, chrome.chrome_bg, tint));
            }
            match mode {
                SidebarMode::Rail => paint_rail_row(canvas, rect, model, row),
                SidebarMode::Expanded(_) => self.paint_row(canvas, rect, model, row),
            }
            if self.focused == Some(row) {
                canvas.focus_ring(rect);
            }
        }
    }

    fn paint_row(&self, canvas: &mut Canvas<'_, '_>, rect: Rect, model: &Model, row: SidebarRow) {
        let chrome = canvas.theme.chrome;
        let scale = canvas.scale;
        let pad = scale.px(tokens::SPACING * 3);
        let text = |size, weight, color| TextStyleSpec { size, weight, color };
        match row {
            SidebarRow::Header => {
                let style = text(TextSize::Caption, tokens::WEIGHT_LABEL, chrome.muted);
                canvas.text(strings::PROJECTS, rect.x.saturating_add(pad), rect, style);
            }
            SidebarRow::Project(index) => self.paint_project(canvas, rect, model, index),
            SidebarRow::Session(project, session) => {
                paint_session(canvas, rect, model, (project, session));
            }
            SidebarRow::NewProject => {
                let style = text(TextSize::Body, tokens::WEIGHT_LABEL, chrome.muted);
                canvas.text(strings::NEW_PROJECT_BUTTON, rect.x.saturating_add(pad), rect, style);
            }
        }
    }

    fn paint_project(&self, canvas: &mut Canvas<'_, '_>, rect: Rect, model: &Model, index: usize) {
        let Some(project) = model.projects.get(index) else { return };
        let chrome = canvas.theme.chrome;
        let scale = canvas.scale;
        let pad = scale.px(tokens::SPACING * 3);
        let state = if self.collapsed.contains(&project.id) {
            Disclosure::Collapsed
        } else {
            Disclosure::Expanded
        };
        let metrics = canvas.metrics;
        let arrow_side = canvas.metric(metrics.disclosure_arrow.get());
        let arrow =
            Rect { x: rect.x.saturating_add(pad), width: scale.px(tokens::SPACING * 3), ..rect };
        icons::disclosure(canvas.target, arrow, state, chrome.muted, arrow_side);
        let dot = u32::from(metrics.dot_size.get());
        let chip = Rect {
            x: arrow.right().saturating_add(scale.px(tokens::SPACING)),
            width: scale.px(dot),
            ..rect
        };
        canvas.dot(chip, dot, project.color);
        let name_x = chip.right().saturating_add(scale.px(tokens::SPACING * 2));
        let count = project.sessions.len().to_string();
        let count_width = canvas.text.width(&count, TextSize::Small);
        let count_x = rect.right().saturating_sub(pad).saturating_sub(count_width);
        let name_area = Rect { width: count_x.saturating_sub(name_x), ..rect };
        let name = TextStyleSpec {
            size: TextSize::Body,
            weight: tokens::WEIGHT_PROJECT,
            color: chrome.text,
        };
        canvas.text(&project.name, name_x, name_area, name);
        let muted = TextStyleSpec {
            size: TextSize::Small,
            weight: tokens::WEIGHT_BODY,
            color: chrome.muted,
        };
        canvas.text(&count, count_x, rect, muted);
    }
}

fn paint_session(
    canvas: &mut Canvas<'_, '_>,
    rect: Rect,
    model: &Model,
    (project, session): (usize, usize),
) {
    let Some(entry) = model.projects.get(project).and_then(|p| p.sessions.get(session)) else {
        return;
    };
    let chrome = canvas.theme.chrome;
    let scale = canvas.scale;
    let metrics = canvas.metrics;
    if model.focused == Some(entry.id) {
        canvas.fill(rect, blend(chrome.accent, chrome.chrome_bg, metrics.selected_tint.get()));
    }
    let diameter = u32::from(metrics.dot_size.get());
    let dot = Rect {
        x: rect.x.saturating_add(canvas.metric(metrics.item_indent.get())),
        width: scale.px(diameter),
        ..rect
    };
    let color = match entry.state {
        SessionState::Running => chrome.muted,
        SessionState::Activity => chrome.success,
        SessionState::Bell => chrome.warning,
        SessionState::Exited => chrome.border,
        SessionState::Failed => chrome.danger,
    };
    canvas.dot(dot, diameter, color);
    let x = dot.right().saturating_add(scale.px(tokens::SPACING * 2));
    let pad = scale.px(tokens::SPACING * 3);
    let area = Rect { width: rect.right().saturating_sub(pad).saturating_sub(x), x, ..rect };
    let style =
        TextStyleSpec { size: TextSize::Body, weight: tokens::WEIGHT_SESSION, color: chrome.text };
    canvas.text(&entry.name, x, area, style);
}

fn paint_rail_row(canvas: &mut Canvas<'_, '_>, rect: Rect, model: &Model, row: SidebarRow) {
    let chrome = canvas.theme.chrome;
    let dot = u32::from(canvas.metrics.dot_size.get());
    {
        match row {
            SidebarRow::Project(index) => {
                if let Some(project) = model.projects.get(index) {
                    canvas.dot(rect, dot.saturating_mul(RAIL_CHIP_DOTS), project.color);
                }
            }
            SidebarRow::Session(project, session) => {
                let Some(entry) = model.projects.get(project).and_then(|p| p.sessions.get(session))
                else {
                    return;
                };
                let color =
                    if model.focused == Some(entry.id) { chrome.accent } else { chrome.muted };
                canvas.dot(rect, dot, color);
            }
            SidebarRow::NewProject => {
                let style = TextStyleSpec {
                    size: TextSize::Title,
                    weight: tokens::WEIGHT_LABEL,
                    color: chrome.muted,
                };
                let width = canvas.text.width(strings::NEW_PROJECT_RAIL, TextSize::Title);
                canvas.text(
                    strings::NEW_PROJECT_RAIL,
                    rect.x.saturating_add(rect.width.saturating_sub(width) / 2),
                    rect,
                    style,
                );
            }
            SidebarRow::Header => {}
        }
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
mod tests {
    use super::*;
    use crate::model::{ProjectEntry, SessionEntry};
    use ferrum_proto::{SessionId, Uuid};
    use ferrum_render::Rgb;

    fn model() -> Model {
        let sessions = (1..=2)
            .map(|id| SessionEntry {
                id: SessionId(id),
                name: format!("s{id}"),
                state: SessionState::Running,
            })
            .collect();
        let project = ProjectEntry {
            id: ProjectId(Uuid::from_u128(1)),
            name: "p".into(),
            color: Rgb::BLACK,
            sessions,
        };
        Model { projects: vec![project], ..Model::default() }
    }

    #[test]
    fn rows_stack_and_clicks_act() {
        let mut sidebar = Sidebar::default();
        let model = model();
        let area = Rect::new(0, 36, 248, 840);
        let at = |sidebar: &Sidebar, y| sidebar.hit(&model, area, 28, Point::new(10, y));
        assert_eq!(at(&sidebar, 36), Some(SidebarRow::Header));
        assert_eq!(at(&sidebar, 64), Some(SidebarRow::Project(0)));
        assert_eq!(at(&sidebar, 92 + 28), Some(SidebarRow::Session(0, 1)));
        assert_eq!(at(&sidebar, 36 + 4 * 28), Some(SidebarRow::NewProject));
        assert_eq!(at(&sidebar, 700), None);
        let mut out = Vec::new();
        sidebar.press(SidebarRow::Session(0, 0));
        sidebar.release(&model, Some(SidebarRow::Session(0, 1)), &mut out);
        assert!(out.is_empty(), "released over another row: nothing");
        sidebar.press(SidebarRow::Session(0, 1));
        assert_eq!(sidebar.pressed, Some(SidebarRow::Session(0, 1)), "painted pressed");
        sidebar.release(&model, Some(SidebarRow::Session(0, 1)), &mut out);
        assert_eq!(sidebar.pressed, None);
        sidebar.click(&model, SidebarRow::NewProject, &mut out);
        assert_eq!(out, [Action::FocusSession(SessionId(2)), Action::Command(Command::NewProject)]);
        out.clear();
        sidebar.click(&model, SidebarRow::Project(0), &mut out);
        assert_eq!(at(&sidebar, 92), Some(SidebarRow::NewProject), "collapsed: no session rows");
        sidebar.click(&model, SidebarRow::Project(0), &mut out);
        assert_eq!(at(&sidebar, 92), Some(SidebarRow::Session(0, 0)));
    }

    #[test]
    fn row_heights_follow_the_density() {
        let metrics = Chrome::default();
        assert_eq!(row_height(RowDensity::Comfortable, &metrics, Scale::ONE), 28);
        assert_eq!(row_height(RowDensity::Compact, &metrics, Scale::new(2.0).unwrap()), 48);
    }
}
