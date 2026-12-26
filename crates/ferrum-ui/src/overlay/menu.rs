//! The menu of a session (`docs/09` §2, Q-60): what can be done with its pane and with it, each with
//! its shortcut, *Close session* apart from the rest. And the project header's: *New session*,
//! *Rename*, *Change color/icon*, *Add directory*, *Open directories in new session*, *Duplicate
//! layout*, *Close all sessions*, *Remove project*. Opening a directory with several roots shows one
//! item per root; the two items that end processes ask for a confirmation first. Against a daemon
//! older than protocol 1.3 the items it cannot do are shown disabled with the reason. `Up`/`Down`,
//! `Tab`/`Shift+Tab` move the keyboard, `Enter`/`Space` choose, `Esc` closes.

use ferrum_proto::SessionId;
use ferrum_render::Rect;

use crate::action::{Action, Command};
use crate::draw::{Canvas, TextSize, TextStyleSpec};
use crate::edit::ProjectEdit;
use crate::geometry::Point;
use crate::input::{Key, KeyEvent, KeyState, NamedKey};
use crate::model::ProjectEntry;
use crate::strings;
use crate::theme::blend;
use crate::tokens;
use crate::widgets::form::{self, Element, Step};

use super::controls::{Controls, KeyUse};
use super::{AddDirectory, Ctx, Frame, Overlay, Picker, Protocol, Reply};

/// One item.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Item {
    New,
    Rename,
    ColorIcon,
    AddDirectory,
    OpenDirectories,
    OpenIn(u16),
    Duplicate,
    CloseAll,
    ConfirmCloseAll,
    Remove,
    ConfirmRemove,
    Cancel,
    /// A command on the menu's session.
    Session(Command),
    ShowBeside,
}

/// The pane of a menu's session.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum MenuPane {
    /// One of several.
    Shown,
    /// It fills the area over the others.
    Zoomed,
    /// The only one, zoomed.
    ZoomedAlone,
    /// The only one.
    Alone,
    /// None, while its project is shown.
    Hidden,
    /// None: another project is shown.
    Elsewhere,
}

/// One row: what it does, its text and its shortcut.
#[derive(Debug)]
struct Row {
    item: Item,
    label: String,
    keys: String,
}

const MAIN: [Item; 8] = [
    Item::New,
    Item::Rename,
    Item::ColorIcon,
    Item::AddDirectory,
    Item::OpenDirectories,
    Item::Duplicate,
    Item::CloseAll,
    Item::Remove,
];

const SESSION: [Item; 7] = [
    Item::Session(Command::ZoomPane),
    Item::Session(Command::SplitRight),
    Item::Session(Command::SplitDown),
    Item::Session(Command::Find),
    Item::Session(Command::RenameSession),
    Item::Session(Command::HidePane),
    Item::Session(Command::CloseSession),
];

/// The menu of one project, or of one of its sessions.
#[derive(Debug)]
pub(crate) struct Menu {
    project: ProjectEntry,
    /// The session it is of, and its pane.
    session: Option<(SessionId, MenuPane)>,
    protocol: Protocol,
    items: Vec<Row>,
    anchor: Point,
    pub(super) rect: Rect,
    /// Controls by item index; disabled items are labels.
    controls: Controls<usize>,
    /// The items changed since the last layout.
    dirty: bool,
}

impl Menu {
    /// The menu of `project` with its top-left corner at `anchor`, for a daemon speaking
    /// `protocol`.
    pub(crate) fn new(project: ProjectEntry, anchor: Point, protocol: Protocol) -> Self {
        let mut menu = Self {
            project,
            session: None,
            protocol,
            items: Vec::new(),
            anchor,
            rect: Rect::default(),
            controls: Controls::default(),
            dirty: true,
        };
        menu.show(&MAIN);
        menu
    }

    /// The menu of `session`, with that `pane`, instead; `keys` tells a command's shortcut.
    pub(crate) fn of_session(
        mut self,
        (session, pane): (SessionId, MenuPane),
        keys: impl Fn(Command) -> Option<String>,
    ) -> Self {
        self.session = Some((session, pane));
        self.show(&SESSION.map(|item| match item {
            Item::Session(Command::HidePane) if pane == MenuPane::Hidden => Item::ShowBeside,
            item => item,
        }));
        for row in &mut self.items {
            if let Item::Session(command) = row.item {
                row.keys = keys(command).unwrap_or_default();
            }
        }
        self
    }

    /// The session it is of.
    pub(crate) fn session(&self) -> Option<SessionId> {
        self.session.map(|(session, _)| session)
    }

    /// Whether its session is zoomed: *Zoom pane* is *Show all panes* then.
    fn is_zoomed(&self) -> bool {
        let pane = self.session.map(|(_, pane)| pane);
        matches!(pane, Some(MenuPane::Zoomed | MenuPane::ZoomedAlone))
    }

    /// Whether `item` can be done: by the daemon (the 1.3 messages, `docs/02` §4), or with the pane.
    fn is_available(&self, item: Item) -> bool {
        let pane = self.session.map_or(MenuPane::Elsewhere, |(_, pane)| pane);
        match item {
            Item::AddDirectory | Item::Duplicate | Item::Remove => self.protocol != Protocol::Older,
            Item::Session(Command::ZoomPane) => pane == MenuPane::Shown || self.is_zoomed(),
            Item::Session(Command::HidePane) => {
                matches!(pane, MenuPane::Shown | MenuPane::Zoomed)
            }
            Item::Session(Command::SplitRight | Command::SplitDown | Command::Find) => {
                !matches!(pane, MenuPane::Hidden | MenuPane::Elsewhere)
            }
            _ => true,
        }
    }

    fn show(&mut self, items: &[Item]) {
        let row = |&item| Row { item, label: self.label(item), keys: String::new() };
        self.items = items.iter().map(row).collect();
        self.controls.ui = form::Interaction::default();
        self.dirty = true;
    }

    fn label(&self, item: Item) -> String {
        let sessions = self.project.sessions.len();
        let mut text = String::new();
        match item {
            Item::New => strings::NEW_SESSION.clone_into(&mut text),
            Item::Rename | Item::Session(Command::RenameSession) => {
                strings::MENU_RENAME.clone_into(&mut text);
            }
            Item::ColorIcon => strings::MENU_COLOR_ICON.clone_into(&mut text),
            Item::AddDirectory => strings::MENU_ADD_DIRECTORY.clone_into(&mut text),
            Item::OpenDirectories => strings::MENU_OPEN_DIRECTORIES.clone_into(&mut text),
            Item::OpenIn(root) => {
                let dir = self.project.roots.get(usize::from(root)).map_or("", String::as_str);
                text = strings::MENU_OPEN_IN.replace(strings::DIR, dir);
            }
            Item::Duplicate => strings::MENU_DUPLICATE_LAYOUT.clone_into(&mut text),
            Item::CloseAll => strings::MENU_CLOSE_ALL.clone_into(&mut text),
            Item::ConfirmCloseAll => strings::fill(strings::CONFIRM_CLOSE_ALL, sessions, &mut text),
            Item::Remove => strings::MENU_REMOVE.clone_into(&mut text),
            Item::ConfirmRemove => strings::fill(strings::CONFIRM_REMOVE, sessions, &mut text),
            Item::Cancel => strings::CANCEL.clone_into(&mut text),
            Item::ShowBeside => strings::MENU_SHOW_BESIDE.clone_into(&mut text),
            Item::Session(Command::Find) => strings::MENU_FIND.clone_into(&mut text),
            Item::Session(Command::ZoomPane) if self.is_zoomed() => {
                strings::MENU_SHOW_ALL_PANES.clone_into(&mut text);
            }
            Item::Session(command) => {
                command.info().map_or("", |info| info.title).clone_into(&mut text);
            }
        }
        if !self.is_available(item) && self.session.is_none() {
            text.push(' ');
            text.push_str(strings::NEEDS_NEWER_DAEMON);
        }
        text
    }

    pub(super) fn layout(&mut self, frame: &Frame<'_>) {
        let pad = frame.step(3);
        let width = |row: &Row| {
            let keys = if row.keys.is_empty() {
                0
            } else {
                frame.text.width(&row.keys, TextSize::Body).saturating_add(pad.saturating_mul(2))
            };
            frame.text.width(&row.label, TextSize::Body).saturating_add(keys)
        };
        let widest = self.items.iter().map(width).max().unwrap_or_default();
        let width = widest.saturating_add(pad.saturating_mul(2));
        let count = u32::try_from(self.items.len()).unwrap_or(u32::MAX);
        let apart = if self.session.is_some() { frame.step(2) } else { 0 };
        let height =
            frame.row.saturating_mul(count).saturating_add(frame.step(2)).saturating_add(apart);
        self.rect = super::anchored(frame.area, (width, height), self.anchor);
        if self.dirty || self.controls.elements.len() != self.items.len() {
            self.controls.elements = self.elements();
            self.dirty = false;
        }
        let mut rows = self.rows(frame);
        let last = self.items.len().saturating_sub(1);
        for (index, element) in self.controls.elements.iter_mut().enumerate() {
            let mut rect = rows.next_row();
            if index == last {
                rect.y = rect.y.saturating_add(apart);
            }
            match element {
                Element::Control { rect: at, .. } | Element::Label { rect: at, .. } => *at = rect,
            }
        }
    }

    /// The items as elements without a place yet.
    fn elements(&self) -> Vec<Element<usize>> {
        let element = |(id, row): (usize, &Row)| {
            let rect = Rect::default();
            if self.is_available(row.item) {
                return Element::Control { rect, id };
            }
            // Painted in the theme's tertiary text color (`paint`).
            let style = form::body(ferrum_render::Rgb::BLACK);
            Element::Label { rect, text: row.label.clone(), style }
        };
        self.items.iter().enumerate().map(element).collect()
    }

    fn rows(&self, frame: &Frame<'_>) -> form::Rows {
        form::Rows::new(crate::geometry::inset(self.rect, 0, frame.step(1)), frame.row, 0)
    }

    pub(super) fn hover(&mut self, point: Point) -> bool {
        self.controls.hover(point)
    }

    pub(super) fn release(&mut self) -> bool {
        self.controls.release()
    }

    pub(super) fn click(&mut self, point: Point, ctx: &mut Ctx<'_>) -> Reply {
        match self.controls.press(point) {
            Some(index) => self.choose(index, ctx),
            None => Reply::Keep,
        }
    }

    pub(super) fn key(&mut self, event: &KeyEvent<'_>, ctx: &mut Ctx<'_>) -> Reply {
        if event.state == KeyState::Released {
            return Reply::Keep;
        }
        let step = match event.key {
            Key::Named(NamedKey::Down) => Some(Step::Forward),
            Key::Named(NamedKey::Up) => Some(Step::Backward),
            _ => None,
        };
        if let Some(step) = step {
            self.controls.step(step);
            return Reply::Keep;
        }
        match self.controls.key(event, |_| false) {
            KeyUse::Close => Reply::Close,
            KeyUse::Activate => {
                self.controls.ui.focused.map_or(Reply::Keep, |index| self.choose(index, ctx))
            }
            KeyUse::Moved | KeyUse::Other => Reply::Keep,
        }
    }

    fn choose(&mut self, index: usize, ctx: &mut Ctx<'_>) -> Reply {
        let Some(item) = self.items.get(index).map(|row| row.item) else { return Reply::Keep };
        if !self.is_available(item) {
            return Reply::Keep;
        }
        let id = self.project.id;
        let mut edit = |edit| {
            ctx.out.push(Action::EditProject(id, edit));
            Reply::Close
        };
        match item {
            Item::Rename => Reply::RenameProject(id),
            Item::ColorIcon => {
                let picker = Picker::new(&self.project, self.anchor);
                Reply::Replace(Box::new(Overlay::Picker(Box::new(picker))))
            }
            Item::AddDirectory => {
                let dialog = AddDirectory::new(id);
                Reply::Replace(Box::new(Overlay::AddDirectory(Box::new(dialog))))
            }
            Item::OpenDirectories if self.project.roots.len() > 1 => {
                let roots = (0..self.project.roots.len()).filter_map(|r| u16::try_from(r).ok());
                let items: Vec<Item> = roots.map(Item::OpenIn).collect();
                self.show(&items);
                Reply::Keep
            }
            Item::OpenDirectories => edit(ProjectEdit::NewSessionIn(0)),
            Item::OpenIn(root) => edit(ProjectEdit::NewSessionIn(root)),
            Item::Duplicate => edit(ProjectEdit::DuplicateLayout(
                strings::COPY_OF.replace(strings::NAME, &self.project.name),
            )),
            Item::CloseAll => self.confirm(Item::ConfirmCloseAll),
            Item::ConfirmCloseAll => edit(ProjectEdit::CloseAllSessions),
            Item::Remove => self.confirm(Item::ConfirmRemove),
            Item::ConfirmRemove => edit(ProjectEdit::Remove),
            Item::Cancel => Reply::Close,
            Item::New => edit(ProjectEdit::NewSession),
            Item::ShowBeside => self.session().map_or(Reply::Close, Reply::ShowBeside),
            Item::Session(Command::ZoomPane) if self.is_zoomed() => Reply::EndZoom,
            Item::Session(command) => {
                self.session().map_or(Reply::Close, |session| Reply::OnSession(command, session))
            }
        }
    }

    fn confirm(&mut self, item: Item) -> Reply {
        self.show(&[item, Item::Cancel]);
        Reply::Keep
    }

    pub(super) fn paint(&self, canvas: &mut Canvas<'_, '_>) {
        form::panel(canvas, self.rect);
        let chrome = canvas.theme.chrome;
        let pad = canvas.scale.px(tokens::SPACING * 3);
        let ui = &self.controls.ui;
        for (element, row) in self.controls.elements.iter().zip(&self.items) {
            let rect = element.rect();
            let (color, keys_color) = if let Element::Control { id, .. } = element {
                let tint = if ui.pressed == Some(*id) {
                    Some(canvas.metrics.selected_tint.get())
                } else if ui.hovered == Some(*id) || ui.focused == Some(*id) {
                    Some(canvas.metrics.hover_tint.get())
                } else {
                    None
                };
                if let Some(tint) = tint {
                    canvas.fill(rect, blend(chrome.accent, chrome.chrome_bg, tint));
                }
                let danger = matches!(row.item, Item::ConfirmRemove | Item::ConfirmCloseAll);
                (if danger { chrome.danger } else { chrome.text }, chrome.muted)
            } else {
                (chrome.tertiary, chrome.tertiary)
            };
            let style = TextStyleSpec { size: TextSize::Body, weight: tokens::WEIGHT_LABEL, color };
            canvas.text(&row.label, rect.x.saturating_add(pad), rect, style);
            let keys = canvas.text.width(&row.keys, TextSize::Body).saturating_add(pad);
            canvas.text(&row.keys, rect.right().saturating_sub(keys), rect, form::body(keys_color));
        }
        if let Some(last) = self.controls.elements.last().filter(|_| self.session.is_some()) {
            let y = last.rect().y.saturating_sub(canvas.scale.px(tokens::SPACING));
            let line = Rect { y, height: canvas.scale.line(1), ..self.rect };
            canvas.fill(crate::geometry::inset(line, pad, 0), chrome.border);
        }
        self.controls.paint_ring(canvas, |_| false);
    }
}

#[cfg(test)]
mod tests;
