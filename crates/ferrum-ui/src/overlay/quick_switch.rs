//! The quick switch (`FR-PROJ-006`, `docs/09` §6, `Ctrl/Cmd+P`): fuzzy search over projects and
//! sessions ([`fuzzy`](crate::fuzzy)); and the command palette (`FR-UI-006`, `Ctrl/Cmd+Shift+P`):
//! the same over every command, with its shortcut, *Rename session* asking for the name next. Up and Down (or `Tab` and `Shift+Tab`) choose, Enter shows
//! the choice, `Ctrl/Cmd+Enter` opens a session in a split, `Esc` closes; the pointer chooses
//! the row it is over and shows the one it holds down. The list holds as many rows as fit the
//! window, and is searched again only when the query or the model changes.

use ferrum_proto::SessionId;
use ferrum_render::Rect;

use crate::action::{Action, COMMANDS, Command, CommandInfo};
use crate::draw::{Canvas, TextSize, TextStyleSpec};
use crate::edit::{ProjectEdit, SwitchTarget};
use crate::fuzzy;
use crate::geometry::Point;
use crate::input::{Key, KeyEvent, KeyState, Modifiers, NamedKey};
use crate::keymap::Keymap;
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
    target: Target,
    label: String,
    /// The command's shortcut.
    keys: String,
    score: u32,
}

/// What a result opens or runs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Target {
    Place(SwitchTarget),
    Command(Command),
}

/// What is searched.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
enum Among {
    /// Projects and sessions.
    #[default]
    Places,
    /// Every command, with its shortcut as text.
    Commands(Vec<(&'static CommandInfo, String)>),
    /// Nothing: the text is the new name of this session.
    NameOf(SessionId),
}

/// The quick switch.
#[derive(Debug)]
pub(crate) struct QuickSwitch {
    pub(super) query: TextInput,
    among: Among,
    /// The session the palette's commands are about, and the longest name it can get.
    session: Option<(SessionId, usize)>,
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
            among: Among::default(),
            session: None,
            hits: Vec::new(),
            chosen: 0,
            rect: Rect::default(),
            elements: Vec::new(),
            input_rect: Rect::default(),
            pressed: None,
        }
    }
}

/// Puts `hit` after the hits that are as good or better. The lists are short, and a sort of its own
/// for this type is 7 KB of code (NFR-SIZE-01).
fn place(hits: &mut Vec<Hit>, hit: Hit) {
    let at = hits.partition_point(|other| other.score >= hit.score);
    hits.insert(at, hit);
}

/// Every command matching `query`, best first (a tie keeps the table's order).
fn search_commands(commands: &[(&'static CommandInfo, String)], query: &str) -> Vec<Hit> {
    let hit = |(info, keys): &(&CommandInfo, String)| {
        let score = fuzzy::score(query, info.title)?;
        let (target, label) = (Target::Command(info.command), info.title.to_owned());
        Some(Hit { target, label, keys: keys.clone(), score })
    };
    let mut hits = Vec::new();
    commands.iter().filter_map(hit).for_each(|hit| place(&mut hits, hit));
    hits
}

/// Every project and session matching `query`, best first (a tie keeps the sidebar order).
fn search(model: &Model, query: &str) -> Vec<Hit> {
    let mut hits = Vec::new();
    for project in &model.projects {
        if let Some(score) = fuzzy::score(query, &project.name) {
            let target = Target::Place(SwitchTarget::Project(project.id));
            let label = project.name.clone();
            place(&mut hits, Hit { target, label, keys: String::new(), score });
        }
        for session in &project.sessions {
            let label = strings::SWITCH_SESSION
                .replace(strings::NAME, &session.name)
                .replace(strings::PROJECT, &project.name);
            if let Some(score) = fuzzy::score(query, &label) {
                let target = Target::Place(SwitchTarget::Session(session.id));
                place(&mut hits, Hit { target, label, keys: String::new(), score });
            }
        }
    }
    hits
}

impl QuickSwitch {
    /// Whether it asks for the new name of a session.
    pub(crate) fn is_naming(&self) -> bool {
        matches!(self.among, Among::NameOf(_))
    }

    /// The palette is about no session any more: *Rename session* does nothing.
    pub(crate) fn forget_session(&mut self) {
        self.session = None;
    }

    /// The command palette with the shortcuts of `keymap`.
    /// `session` is the focused one and the longest name it can get.
    pub(crate) fn palette(
        platform: Platform,
        keymap: &Keymap,
        session: Option<(SessionId, usize)>,
    ) -> Self {
        let is_offered = |info: &&CommandInfo| match info.command {
            Command::CommandPalette => false,
            Command::RenameSession => session.is_some(),
            _ => info.is_on(platform),
        };
        let keys = |info: &'static CommandInfo| {
            (info, keymap.text_of(info.command, platform).unwrap_or_default())
        };
        let commands = COMMANDS.iter().filter(is_offered).map(keys).collect();
        Self { among: Among::Commands(commands), session, ..Self::default() }
    }

    pub(super) fn layout(&mut self, frame: &super::Frame<'_>, model: &Model) {
        self.hits = match &self.among {
            Among::Places => search(model, self.query.text()),
            Among::Commands(commands) => search_commands(commands, self.query.text()),
            Among::NameOf(_) => Vec::new(),
        };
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
        if let Among::NameOf(session) = self.among {
            let name = self.query.text().trim().to_owned();
            ctx.out.push(Action::RenameSession { session, name });
            return super::Reply::Close;
        }
        let place = match self.hits.get(self.chosen).map(|hit| hit.target) {
            Some(Target::Place(place)) => place,
            Some(Target::Command(Command::RenameSession)) => {
                let Some((session, chars)) = self.session else { return super::Reply::Keep };
                (self.among, self.query) = (Among::NameOf(session), TextInput::new("", chars));
                return super::Reply::Keep;
            }
            Some(Target::Command(command)) => return super::Reply::Run(command),
            None => return super::Reply::Keep,
        };
        ctx.out.push(match (place, opening) {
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
            let hint = match self.among {
                Among::Places => strings::HINT_SWITCH,
                Among::Commands(_) => strings::HINT_PALETTE,
                Among::NameOf(_) => strings::HINT_SESSION_NAME,
            };
            canvas.text(hint, x, self.input_rect, form::body(chrome.tertiary));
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
                Target::Place(SwitchTarget::Project(_)) => tokens::WEIGHT_PROJECT,
                Target::Place(SwitchTarget::Session(_)) | Target::Command(_) => {
                    tokens::WEIGHT_SESSION
                }
            };
            let style = TextStyleSpec { size: TextSize::Body, weight, color: chrome.text };
            let keys_x = rect
                .right()
                .saturating_sub(canvas.text.width(&hit.keys, TextSize::Body))
                .saturating_sub(pad);
            let label = Rect { width: keys_x.saturating_sub(rect.x), ..*rect };
            canvas.text(&hit.label, rect.x.saturating_add(pad), label, style);
            canvas.text(&hit.keys, keys_x, *rect, form::body(chrome.muted));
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
mod tests;
