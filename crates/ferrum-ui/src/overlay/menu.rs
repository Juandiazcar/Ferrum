//! The project header's menu (`docs/09` §2): *Rename*, *Change color/icon*, *Add directory*,
//! *Open directories in new session*, *Duplicate layout*, *Close all sessions*, *Remove
//! project*. Opening a directory with several roots shows one item per root; the two items that
//! end processes ask for a confirmation first. Against a daemon older than protocol 1.3 the
//! items it cannot do are shown disabled with the reason. `Up`/`Down`, `Tab`/`Shift+Tab` move
//! the keyboard, `Enter`/`Space` choose, `Esc` closes.

use ferrum_render::Rect;

use crate::action::Action;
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
}

impl Item {
    /// Whether a daemon speaking `protocol` can do it (the 1.3 messages: `docs/02` §4).
    fn is_available(self, protocol: Protocol) -> bool {
        protocol == Protocol::Projects
            || !matches!(self, Self::AddDirectory | Self::Duplicate | Self::Remove)
    }
}

const MAIN: [Item; 7] = [
    Item::Rename,
    Item::ColorIcon,
    Item::AddDirectory,
    Item::OpenDirectories,
    Item::Duplicate,
    Item::CloseAll,
    Item::Remove,
];

/// The menu of one project.
#[derive(Debug)]
pub(crate) struct Menu {
    project: ProjectEntry,
    protocol: Protocol,
    items: Vec<(Item, String)>,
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

    fn show(&mut self, items: &[Item]) {
        self.items = items.iter().map(|&item| (item, self.label(item))).collect();
        self.controls.ui = form::Interaction::default();
        self.dirty = true;
    }

    fn label(&self, item: Item) -> String {
        let sessions = self.project.sessions.len();
        let mut text = String::new();
        match item {
            Item::Rename => strings::MENU_RENAME.clone_into(&mut text),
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
        }
        if !item.is_available(self.protocol) {
            text.push(' ');
            text.push_str(strings::NEEDS_NEWER_DAEMON);
        }
        text
    }

    pub(super) fn layout(&mut self, frame: &Frame<'_>) {
        let pad = frame.step(3);
        let widest = self.items.iter().map(|(_, l)| frame.text.width(l, TextSize::Body)).max();
        let width = widest.unwrap_or_default().saturating_add(pad.saturating_mul(2));
        let count = u32::try_from(self.items.len()).unwrap_or(u32::MAX);
        let height = frame.row.saturating_mul(count).saturating_add(frame.step(2));
        self.rect = super::anchored(frame.area, (width, height), self.anchor);
        if !self.dirty && self.controls.elements.len() == self.items.len() {
            let mut rows = self.rows(frame);
            for element in &mut self.controls.elements {
                let rect = rows.next_row();
                match element {
                    Element::Control { rect: at, .. } | Element::Label { rect: at, .. } => {
                        *at = rect;
                    }
                }
            }
            return;
        }
        let mut rows = self.rows(frame);
        let protocol = self.protocol;
        self.controls.elements = self
            .items
            .iter()
            .enumerate()
            .map(|(id, (item, label))| {
                let rect = rows.next_row();
                if item.is_available(protocol) {
                    Element::Control { rect, id }
                } else {
                    // Painted in the theme's tertiary text color (`paint`).
                    let style = form::body(ferrum_render::Rgb::BLACK);
                    Element::Label { rect, text: label.clone(), style }
                }
            })
            .collect();
        self.dirty = false;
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
            self.controls.ui.step(&self.controls.elements, step);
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
        let Some(&(item, _)) = self.items.get(index) else { return Reply::Keep };
        if !item.is_available(self.protocol) {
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
                let dialog = AddDirectory::new(id, self.project.roots.clone());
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
        for element in &self.controls.elements {
            let (rect, label, color) = match element {
                Element::Control { rect, id } => {
                    let Some((item, label)) = self.items.get(*id) else { continue };
                    let lit = ui.hovered == Some(*id) || ui.focused == Some(*id);
                    let tint = if ui.pressed == Some(*id) {
                        Some(canvas.metrics.selected_tint.get())
                    } else if lit {
                        Some(canvas.metrics.hover_tint.get())
                    } else {
                        None
                    };
                    if let Some(tint) = tint {
                        canvas.fill(*rect, blend(chrome.accent, chrome.chrome_bg, tint));
                    }
                    let danger = matches!(item, Item::ConfirmRemove | Item::ConfirmCloseAll);
                    (*rect, label.as_str(), if danger { chrome.danger } else { chrome.text })
                }
                Element::Label { rect, text, .. } => (*rect, text.as_str(), chrome.tertiary),
            };
            let style = TextStyleSpec { size: TextSize::Body, weight: tokens::WEIGHT_LABEL, color };
            canvas.text(label, rect.x.saturating_add(pad), rect, style);
        }
        self.controls.paint_ring(canvas, |_| false);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::input::Modifiers;
    use crate::layout::Platform;
    use ferrum_proto::{ProjectId, Uuid};

    fn entry(roots: usize) -> ProjectEntry {
        ProjectEntry {
            id: ProjectId(Uuid::from_u128(7)),
            name: "shop".into(),
            color: ferrum_render::Rgb::BLACK,
            icon: None,
            roots: (0..roots).map(|r| format!("/r{r}")).collect(),
            sessions: Vec::new(),
        }
    }

    fn menu(roots: usize) -> Menu {
        Menu::new(entry(roots), Point::new(0, 0), Protocol::Projects)
    }

    fn choose(menu: &mut Menu, item: Item, out: &mut Vec<Action>) -> Reply {
        let index = menu.items.iter().position(|(i, _)| *i == item).unwrap();
        let mut ctx = Ctx { platform: Platform::Other, out };
        menu.choose(index, &mut ctx)
    }

    fn press(menu: &mut Menu, key: Key, modifiers: Modifiers, out: &mut Vec<Action>) -> Reply {
        menu.key(&KeyEvent::press(key, modifiers), &mut Ctx { platform: Platform::Other, out })
    }

    #[test]
    fn items_ask_for_their_edit() {
        let mut out = Vec::new();
        let mut menu = menu(1);
        assert_eq!(menu.items.len(), MAIN.len());
        assert!(matches!(choose(&mut menu, Item::Rename, &mut out), Reply::RenameProject(_)));
        assert!(matches!(choose(&mut menu, Item::Duplicate, &mut out), Reply::Close));
        assert!(matches!(choose(&mut menu, Item::OpenDirectories, &mut out), Reply::Close));
        let id = ProjectId(Uuid::from_u128(7));
        assert_eq!(
            out,
            [
                Action::EditProject(id, ProjectEdit::DuplicateLayout("shop copy".into())),
                Action::EditProject(id, ProjectEdit::NewSessionIn(0)),
            ]
        );
    }

    #[test]
    fn several_roots_and_destructive_items_take_a_second_step() {
        let mut out = Vec::new();
        let mut menu = menu(2);
        assert!(matches!(choose(&mut menu, Item::OpenDirectories, &mut out), Reply::Keep));
        assert_eq!(
            menu.items.iter().map(|(_, l)| l.as_str()).collect::<Vec<_>>(),
            ["New session in /r0", "New session in /r1"]
        );
        assert!(matches!(choose(&mut menu, Item::OpenIn(1), &mut out), Reply::Close));
        let mut menu = self::menu(1);
        assert!(matches!(choose(&mut menu, Item::Remove, &mut out), Reply::Keep));
        assert!(matches!(choose(&mut menu, Item::Cancel, &mut out), Reply::Close));
        let mut menu = self::menu(1);
        let _reply = choose(&mut menu, Item::Remove, &mut out);
        let _reply = choose(&mut menu, Item::ConfirmRemove, &mut out);
        assert_eq!(
            out.last(),
            Some(&Action::EditProject(ProjectId(Uuid::from_u128(7)), ProjectEdit::Remove))
        );
    }

    #[test]
    fn an_older_daemon_gets_the_items_it_cannot_do_disabled_and_explained() {
        let mut out = Vec::new();
        let mut menu = Menu::new(entry(1), Point::new(0, 0), Protocol::Older);
        for item in [Item::AddDirectory, Item::Duplicate, Item::Remove] {
            assert!(matches!(choose(&mut menu, item, &mut out), Reply::Keep));
            let (_, label) = menu.items.iter().find(|(i, _)| *i == item).unwrap();
            assert!(label.ends_with(strings::NEEDS_NEWER_DAEMON), "{label}");
        }
        assert!(out.is_empty(), "nothing is asked of the daemon");
        assert!(matches!(choose(&mut menu, Item::CloseAll, &mut out), Reply::Keep), "available");
    }

    #[test]
    fn the_keyboard_walks_the_items_both_ways_and_chooses() {
        let mut out = Vec::new();
        let mut menu = Menu::new(entry(1), Point::new(0, 0), Protocol::Older);
        menu.controls.elements = (0..menu.items.len())
            .filter(|i| menu.items[*i].0.is_available(Protocol::Older))
            .map(|id| Element::Control { rect: Rect::default(), id })
            .collect();
        let tab = Key::Named(NamedKey::Tab);
        let _keep = press(&mut menu, tab, Modifiers::NONE, &mut out);
        assert_eq!(menu.controls.ui.focused, Some(0), "Rename first");
        let _keep = press(&mut menu, tab, Modifiers::SHIFT, &mut out);
        let last = menu.items.iter().rposition(|(i, _)| i.is_available(Protocol::Older));
        assert_eq!(menu.controls.ui.focused, last, "Shift+Tab goes back, skipping disabled items");
        let _keep = press(&mut menu, Key::Named(NamedKey::Down), Modifiers::NONE, &mut out);
        assert_eq!(menu.controls.ui.focused, Some(0), "wrapping");
        let reply = press(&mut menu, Key::Char(' '), Modifiers::NONE, &mut out);
        assert!(matches!(reply, Reply::RenameProject(_)), "Space chooses");
    }
}
