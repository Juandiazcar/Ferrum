//! The quick switch (`FR-PROJ-006`, `docs/09` §6, `Ctrl/Cmd+P`): fuzzy search over projects and
//! sessions ([`fuzzy`](crate::fuzzy)). Up and Down (or `Tab` and `Shift+Tab`) choose, Enter shows
//! the choice, `Ctrl/Cmd+Enter` opens a session in a split, `Esc` closes; the pointer chooses
//! the row it is over and shows the one it holds down. The list holds as many rows as fit the
//! window, and is searched again only when the query or the model changes.

use ferrum_render::Rect;

use crate::action::Action;
use crate::draw::{Canvas, TextSize, TextStyleSpec};
use crate::edit::{ProjectEdit, SwitchTarget};
use crate::fuzzy;
use crate::geometry::Point;
use crate::input::{Key, KeyEvent, KeyState, Modifiers, NamedKey};
use crate::layout::Platform;
use crate::model::Model;
use crate::strings;
use crate::text_input::{TextInput, TextOutcome};
use crate::theme::blend;
use crate::tokens;
use crate::widgets::form::{self, Element, Focus, Rows};

/// Longest query in characters: longer than any project or session name it can match (the hard
/// name cap of the project model).
fn query_chars() -> usize {
    usize::from(ferrum_config::MaxNameChars::MAX)
}

/// One result.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Hit {
    target: SwitchTarget,
    label: String,
    score: u32,
}

/// The quick switch.
#[derive(Debug)]
pub(crate) struct QuickSwitch {
    pub(super) query: TextInput,
    hits: Vec<Hit>,
    chosen: usize,
    pub(super) rect: Rect,
    elements: Vec<Element<usize>>,
    input_rect: Rect,
    /// The row held down by the pointer.
    pressed: Option<usize>,
}

impl Default for QuickSwitch {
    fn default() -> Self {
        Self {
            query: TextInput::new("", query_chars()),
            hits: Vec::new(),
            chosen: 0,
            rect: Rect::default(),
            elements: Vec::new(),
            input_rect: Rect::default(),
            pressed: None,
        }
    }
}

/// Every project and session matching `query`, best first (a tie keeps the sidebar order).
fn search(model: &Model, query: &str) -> Vec<Hit> {
    let mut hits = Vec::new();
    for project in &model.projects {
        if let Some(score) = fuzzy::score(query, &project.name) {
            let target = SwitchTarget::Project(project.id);
            hits.push(Hit { target, label: project.name.clone(), score });
        }
        for session in &project.sessions {
            let label = strings::SWITCH_SESSION
                .replace(strings::NAME, &session.name)
                .replace(strings::PROJECT, &project.name);
            if let Some(score) = fuzzy::score(query, &label) {
                hits.push(Hit { target: SwitchTarget::Session(session.id), label, score });
            }
        }
    }
    hits.sort_by_key(|hit| std::cmp::Reverse(hit.score));
    hits
}

impl QuickSwitch {
    pub(super) fn layout(&mut self, frame: &super::Frame<'_>, model: &Model) {
        self.hits = search(model, self.query.text());
        let width = frame.scale.px(u32::from(frame.metrics.dialog_width.get()));
        let room = frame.area.height.saturating_sub(frame.step(16)) / frame.row.max(1);
        let shown = self.hits.len().min(usize::try_from(room.saturating_sub(1)).unwrap_or(0));
        self.chosen = self.chosen.min(shown.saturating_sub(1));
        let rows_count = u32::try_from(shown.saturating_add(1)).unwrap_or(u32::MAX);
        let height = frame.row.saturating_mul(rows_count).saturating_add(frame.step(4));
        self.rect = super::placed(frame.area, (width, height), frame.step(8));
        let mut rows = Rows::new(
            crate::geometry::inset(self.rect, frame.step(2), frame.step(2)),
            frame.row,
            0,
        );
        self.input_rect = rows.next_row();
        self.elements =
            (0..shown).map(|id| Element::Control { rect: rows.next_row(), id }).collect();
    }

    pub(super) fn hover(&mut self, point: Point) -> bool {
        match Element::hit(&self.elements, point) {
            Some(index) if index != self.chosen => {
                self.chosen = index;
                true
            }
            _ => false,
        }
    }

    pub(super) fn release(&mut self) -> bool {
        self.pressed.take().is_some()
    }

    pub(super) fn click(&mut self, point: Point, ctx: &mut super::Ctx<'_>) -> super::Reply {
        match Element::hit(&self.elements, point) {
            Some(index) => {
                self.chosen = index;
                self.pressed = Some(index);
                self.go(Opening::Show, ctx)
            }
            None => super::Reply::Keep,
        }
    }

    pub(super) fn key(&mut self, event: &KeyEvent<'_>, ctx: &mut super::Ctx<'_>) -> super::Reply {
        if event.state != KeyState::Released {
            let last = self.elements.len().saturating_sub(1);
            match event.key {
                Key::Named(NamedKey::Tab) if event.modifiers.contains(Modifiers::SHIFT) => {
                    self.chosen = self.chosen.saturating_sub(1);
                }
                Key::Named(NamedKey::Down | NamedKey::Tab) => {
                    self.chosen = (self.chosen + 1).min(last);
                }
                Key::Named(NamedKey::Up) => self.chosen = self.chosen.saturating_sub(1),
                Key::Named(NamedKey::Enter) => {
                    let command = match ctx.platform {
                        Platform::Mac => Modifiers::SUPER,
                        Platform::Other => Modifiers::CTRL,
                    };
                    let split = event.modifiers.contains(command);
                    return self.go(if split { Opening::Split } else { Opening::Show }, ctx);
                }
                _ => return self.edit(event, ctx),
            }
            return super::Reply::Keep;
        }
        super::Reply::Keep
    }

    /// The query changed: the first result is chosen.
    pub(super) fn typed(&mut self) {
        self.chosen = 0;
    }

    fn edit(&mut self, event: &KeyEvent<'_>, ctx: &mut super::Ctx<'_>) -> super::Reply {
        match self.query.handle_key(event, ctx.platform) {
            TextOutcome::Cancel => super::Reply::Close,
            TextOutcome::Changed => {
                self.typed();
                super::Reply::Keep
            }
            TextOutcome::PasteRequested(input) => {
                ctx.out.push(Action::PasteText(input));
                super::Reply::Keep
            }
            TextOutcome::Copy(text) => {
                ctx.out.push(Action::CopyText(text));
                super::Reply::Keep
            }
            _ => super::Reply::Keep,
        }
    }

    fn go(&mut self, opening: Opening, ctx: &mut super::Ctx<'_>) -> super::Reply {
        let Some(hit) = self.hits.get(self.chosen) else { return super::Reply::Keep };
        ctx.out.push(match (hit.target, opening) {
            (SwitchTarget::Project(project), _) => Action::EditProject(project, ProjectEdit::Show),
            (SwitchTarget::Session(session), Opening::Show) => Action::FocusSession(session),
            (SwitchTarget::Session(session), Opening::Split) => Action::OpenInSplit(session),
        });
        super::Reply::Close
    }

    pub(super) fn paint(&self, canvas: &mut Canvas<'_, '_>) {
        form::panel(canvas, self.rect);
        let chrome = canvas.theme.chrome;
        form::input(canvas, self.input_rect, &self.query, Focus::Focused);
        if self.query.text().is_empty() {
            let x = self.input_rect.x.saturating_add(canvas.scale.px(tokens::SPACING * 2));
            canvas.text(strings::HINT_SWITCH, x, self.input_rect, form::body(chrome.tertiary));
        }
        let pad = canvas.scale.px(tokens::SPACING * 3);
        for element in &self.elements {
            let Element::Control { rect, id } = element else { continue };
            let Some(hit) = self.hits.get(*id) else { continue };
            if *id == self.chosen {
                let tint = canvas.metrics.selected_tint.get();
                canvas.fill(*rect, blend(chrome.accent, chrome.chrome_bg, tint));
            }
            if self.pressed == Some(*id) {
                canvas.focus_ring(*rect);
            }
            let weight = match hit.target {
                SwitchTarget::Project(_) => tokens::WEIGHT_PROJECT,
                SwitchTarget::Session(_) => tokens::WEIGHT_SESSION,
            };
            let style = TextStyleSpec { size: TextSize::Body, weight, color: chrome.text };
            canvas.text(&hit.label, rect.x.saturating_add(pad), *rect, style);
        }
    }
}

/// How a chosen session opens.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Opening {
    Show,
    Split,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{ProjectEntry, SessionChips, SessionDetails, SessionEntry, SessionState};
    use ferrum_proto::{ProjectId, SessionId, Uuid};

    fn model() -> Model {
        let session = |id, name: &str| SessionEntry {
            id: SessionId(id),
            name: name.into(),
            state: SessionState::Running,
            details: SessionDetails::default(),
            chips: SessionChips::default(),
        };
        let project = |id, name: &str, sessions| ProjectEntry {
            id: ProjectId(Uuid::from_u128(id)),
            name: name.into(),
            color: ferrum_render::Rgb::BLACK,
            icon: None,
            roots: Vec::new(),
            sessions,
        };
        Model {
            projects: vec![
                project(1, "Helpdesk", vec![session(1, "backend"), session(2, "frontend")]),
                project(2, "Nokai", vec![session(3, "server")]),
            ],
            ..Model::default()
        }
    }

    #[test]
    fn the_best_match_comes_first_and_both_kinds_are_searched() {
        let model = model();
        let hits = search(&model, "front");
        assert_eq!(hits.first().map(|h| h.target), Some(SwitchTarget::Session(SessionId(2))));
        let hits = search(&model, "nok");
        assert_eq!(
            hits.first().map(|h| h.target),
            Some(SwitchTarget::Project(ProjectId(Uuid::from_u128(2))))
        );
        assert_eq!(search(&model, "").len(), 5, "an empty query lists everything");
        assert_eq!(search(&model, "zzz"), []);
    }

    #[test]
    fn enter_shows_and_the_command_enter_splits() {
        let model = model();
        let mut switch = QuickSwitch { hits: search(&model, "server"), ..QuickSwitch::default() };
        let mut out = Vec::new();
        let mut ctx = super::super::Ctx { platform: Platform::Other, out: &mut out };
        let enter = KeyEvent::press(Key::Named(NamedKey::Enter), Modifiers::CTRL);
        assert!(matches!(switch.key(&enter, &mut ctx), super::super::Reply::Close));
        assert_eq!(out, [Action::OpenInSplit(SessionId(3))]);
        let mut out = Vec::new();
        let mut ctx = super::super::Ctx { platform: Platform::Mac, out: &mut out };
        let enter = KeyEvent::press(Key::Named(NamedKey::Enter), Modifiers::NONE);
        let _reply = switch.key(&enter, &mut ctx);
        assert_eq!(out, [Action::FocusSession(SessionId(3))]);
    }
}
