//! The window's overlays (`docs/02` §7: `ContextMenu`, `ColorPicker`, `Dialog`; `docs/09` §2,
//! §3, §6): the project header's menu, the color/icon picker, the new-project and
//! add-directory dialogs and the quick switch. One is open at a time; it takes the keys and the
//! clicks first, is painted over everything else, and closes with `Esc` (`docs/09` §10).
//! A menu, picker or quick switch also closes on a click outside it; a dialog does not.
//! An overlay is laid out when it opens and after each event or change that can move it, never
//! while painting (`docs/03` §3 rule 8: no per-frame allocation).

mod add_directory;
mod close;
mod confirm;
mod controls;
mod dirs;
mod export;
mod import;
mod menu;
mod new_project;
mod page;
mod picker;
mod protocol;
mod quick_switch;
mod recipe;
pub(crate) mod settings;
mod sheet;

use std::path::{Path, PathBuf};

use ferrum_config::Chrome;
use ferrum_render::{Rect, Rgb};

use crate::action::Action;
use crate::draw::{Canvas, TextSize, UiText};
use crate::edit::{DirInfo, PickPurpose};
use crate::geometry::{Point, Scale};
use crate::input::KeyEvent;
use crate::layout::Platform;
use crate::model::Model;
use crate::text_input::TextInput;

pub(crate) use add_directory::AddDirectory;
pub(crate) use close::CloseWindow;
pub(crate) use confirm::{Confirm, Confirmed};
#[cfg(test)]
pub(crate) use confirm::{PASTE_QUIET, READ_QUIET};
pub(crate) use export::Export;
pub(crate) use import::Import;
pub(crate) use menu::{Menu, MenuPane};
pub(crate) use new_project::NewProjectDialog;
pub(crate) use picker::Picker;
pub(crate) use protocol::Protocol;
pub(crate) use quick_switch::QuickSwitch;
pub(crate) use settings::SettingsPanel;

/// Colors offered for projects: the theme's six chromatic ANSI colors, normal then bright
/// (`docs/09` §9: the theme defines them), so they suit every theme.
pub(crate) const SWATCHES: usize = 12;

/// What an overlay is laid out in.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Frame<'a> {
    /// The window's area below the titlebar and above the status bar.
    pub(crate) area: Rect,
    pub(crate) scale: Scale,
    /// Row height (the sidebar's).
    pub(crate) row: u32,
    pub(crate) text: &'a UiText,
    pub(crate) metrics: Chrome,
    /// Project colors offered ([`SWATCHES`]).
    pub(crate) swatches: [Rgb; SWATCHES],
}

impl Frame<'_> {
    /// The 4 px spacing step in physical pixels times `steps`.
    pub(crate) fn step(&self, steps: u32) -> u32 {
        self.scale.px(crate::tokens::SPACING.saturating_mul(steps))
    }

    /// The width of `text` at the body size, padded for a button.
    pub(crate) fn button_width(&self, text: &str) -> u32 {
        self.text.width(text, TextSize::Body).saturating_add(self.step(6))
    }
}

/// What the overlay's owner does after an event.
#[derive(Debug)]
pub(crate) enum Reply {
    /// Keep it open.
    Keep,
    /// Keep it open and say this in the status bar.
    Refuse(crate::Notice),
    /// Close it.
    Close,
    /// Close it and open this one.
    Replace(Box<Overlay>),
    /// Close it and paste this text into the session (a paste confirmed).
    Paste {
        /// The session.
        session: ferrum_proto::SessionId,
        /// The text.
        text: String,
    },
    /// Close it and run this command.
    Run(crate::action::Command),
    /// Close it and rename the project in place (the menu's *Rename*).
    RenameProject(ferrum_proto::ProjectId),
    /// Close it and run this command on the session (a session's menu).
    OnSession(crate::action::Command, ferrum_proto::SessionId),
    /// Close it and end the zoom (*Show all panes*).
    EndZoom,
    /// Close it and show this session in a new split.
    ShowBeside(ferrum_proto::SessionId),
}

/// What an overlay's events can reach.
#[derive(Debug)]
pub(crate) struct Ctx<'a> {
    pub(crate) platform: Platform,
    pub(crate) out: &'a mut Vec<Action>,
}

/// The overlay open.
#[derive(Debug)]
pub(crate) enum Overlay {
    Menu(Menu),
    Picker(Box<Picker>),
    NewProject(Box<NewProjectDialog>),
    AddDirectory(Box<AddDirectory>),
    QuickSwitch(QuickSwitch),
    Confirm(Box<Confirm>),
    CloseWindow(Box<CloseWindow>),
    Export(Box<Export>),
    Import(Box<Import>),
    Settings(Box<SettingsPanel>),
}

impl Overlay {
    /// Lays it out (before painting and hit-testing).
    pub(crate) fn layout(&mut self, frame: &Frame<'_>, model: &Model) {
        match self {
            Self::Menu(menu) => menu.layout(frame),
            Self::Picker(picker) => picker.layout(frame),
            Self::NewProject(dialog) => dialog.layout(frame),
            Self::AddDirectory(dialog) => dialog.layout(frame),
            Self::QuickSwitch(switch) => switch.layout(frame, model),
            Self::Confirm(dialog) => dialog.layout(frame),
            Self::CloseWindow(dialog) => dialog.layout(frame),
            Self::Export(dialog) => dialog.layout(frame),
            Self::Import(dialog) => dialog.layout(frame, model),
            Self::Settings(panel) => {
                panel.follow(model);
                panel.layout(frame);
            }
        }
    }

    /// Its rectangle, as last laid out.
    pub(crate) fn rect(&self) -> Rect {
        match self {
            Self::Menu(menu) => menu.rect,
            Self::Picker(picker) => picker.rect,
            Self::NewProject(dialog) => dialog.rect,
            Self::AddDirectory(dialog) => dialog.rect,
            Self::QuickSwitch(switch) => switch.rect,
            Self::Confirm(dialog) => dialog.rect,
            Self::CloseWindow(dialog) => dialog.rect,
            Self::Export(dialog) => dialog.page.rect,
            Self::Import(dialog) => dialog.page.rect,
            Self::Settings(panel) => panel.rect,
        }
    }

    /// Whether a click outside closes it (menus and popovers; dialogs are modal).
    pub(crate) fn closes_outside(&self) -> bool {
        matches!(self, Self::Menu(_) | Self::Picker(_) | Self::QuickSwitch(_))
    }

    /// A key.
    pub(crate) fn key(&mut self, event: &KeyEvent<'_>, ctx: &mut Ctx<'_>) -> Reply {
        match self {
            Self::Menu(menu) => menu.key(event, ctx),
            Self::Picker(picker) => picker.key(event, ctx),
            Self::NewProject(dialog) => dialog.key(event, ctx),
            Self::AddDirectory(dialog) => dialog.key(event, ctx),
            Self::QuickSwitch(switch) => switch.key(event, ctx),
            Self::Confirm(dialog) => dialog.key(event, ctx),
            Self::CloseWindow(dialog) => dialog.key(event, ctx),
            Self::Export(dialog) => dialog.key(event, ctx),
            Self::Import(dialog) => dialog.key(event, ctx),
            Self::Settings(panel) => panel.key(event, ctx),
        }
    }

    /// A left click inside it.
    pub(crate) fn click(&mut self, point: Point, ctx: &mut Ctx<'_>) -> Reply {
        match self {
            Self::Menu(menu) => menu.click(point, ctx),
            Self::Picker(picker) => picker.click(point, ctx),
            Self::NewProject(dialog) => dialog.click(point, ctx),
            Self::AddDirectory(dialog) => dialog.click(point, ctx),
            Self::QuickSwitch(switch) => switch.click(point, ctx),
            Self::Confirm(dialog) => dialog.click(point, ctx),
            Self::CloseWindow(dialog) => dialog.click(point, ctx),
            Self::Export(dialog) => dialog.click(point, ctx),
            Self::Import(dialog) => dialog.click(point, ctx),
            Self::Settings(panel) => panel.click(point, ctx),
        }
    }

    /// The pointer moved; `true` when the look changed.
    pub(crate) fn hover(&mut self, point: Point) -> bool {
        match self {
            Self::Menu(menu) => menu.hover(point),
            Self::QuickSwitch(switch) => switch.hover(point),
            Self::Picker(picker) => picker.hover(point),
            Self::NewProject(dialog) => dialog.hover(point),
            Self::AddDirectory(dialog) => dialog.hover(point),
            Self::Confirm(dialog) => dialog.hover(point),
            Self::CloseWindow(dialog) => dialog.hover(point),
            Self::Export(dialog) => dialog.page.controls.hover(point),
            Self::Import(dialog) => dialog.page.controls.hover(point),
            Self::Settings(panel) => panel.hover(point),
        }
    }

    /// The left button went up; `true` when a held control changed its look.
    pub(crate) fn release(&mut self) -> bool {
        match self {
            Self::Menu(menu) => menu.release(),
            Self::QuickSwitch(switch) => switch.release(),
            Self::Picker(picker) => picker.release(),
            Self::NewProject(dialog) => dialog.release(),
            Self::AddDirectory(dialog) => dialog.release(),
            Self::Confirm(dialog) => dialog.release(),
            Self::CloseWindow(dialog) => dialog.release(),
            Self::Export(dialog) => dialog.page.controls.release(),
            Self::Import(dialog) => dialog.page.controls.release(),
            Self::Settings(panel) => panel.release(),
        }
    }

    /// The wheel turned by `pixels` (up when negative) at `point`; `true` when a dialog's body
    /// scrolled.
    pub(crate) fn wheel(&mut self, pixels: i32, point: Point) -> bool {
        match self {
            Self::NewProject(dialog) => dialog.wheel(pixels, point),
            Self::AddDirectory(dialog) => dialog.wheel(pixels, point),
            Self::Export(dialog) => dialog.page.wheel(pixels, point),
            Self::Import(dialog) => dialog.page.wheel(pixels, point),
            Self::Settings(panel) => panel.wheel(pixels, point),
            _ => false,
        }
    }

    /// Paints it.
    pub(crate) fn paint(&self, canvas: &mut Canvas<'_, '_>) {
        match self {
            Self::Menu(menu) => menu.paint(canvas),
            Self::Picker(picker) => picker.paint(canvas),
            Self::NewProject(dialog) => dialog.paint(canvas),
            Self::AddDirectory(dialog) => dialog.paint(canvas),
            Self::QuickSwitch(switch) => switch.paint(canvas),
            Self::Confirm(dialog) => dialog.paint(canvas),
            Self::CloseWindow(dialog) => dialog.paint(canvas),
            Self::Export(dialog) => dialog.paint(canvas),
            Self::Import(dialog) => dialog.paint(canvas),
            Self::Settings(panel) => panel.paint(canvas),
        }
    }

    /// The text input with the keyboard, for the IME.
    pub(crate) fn input(&mut self) -> Option<&mut TextInput> {
        match self {
            Self::Menu(_) | Self::Confirm(_) | Self::CloseWindow(_) => None,
            Self::Picker(picker) => picker.focused_input(),
            Self::NewProject(dialog) => dialog.focused_input(),
            Self::AddDirectory(dialog) => dialog.focused_input(),
            Self::Export(dialog) => dialog.input(),
            Self::Import(dialog) => dialog.input(),
            Self::Settings(panel) => panel.focused_input(),
            Self::QuickSwitch(switch) => Some(&mut switch.query),
        }
    }

    /// The input method composes text and no input has the keyboard: a confirmation takes it for
    /// typing.
    pub(crate) fn composing(&mut self) {
        if let Self::Confirm(dialog) = self {
            let _early = dialog.is_early();
        }
    }

    /// The input method typed text and no input has the keyboard.
    pub(crate) fn typed(&mut self) -> Reply {
        match self {
            Self::Confirm(dialog) => dialog.typed(),
            _ => Reply::Keep,
        }
    }

    /// Pastes `text` into the input with the keyboard, with what typing it does.
    pub(crate) fn paste(&mut self, text: &str) {
        let Some(input) = self.input() else { return };
        input.paste(text);
        match self {
            Self::NewProject(dialog) => dialog.typed(),
            Self::QuickSwitch(switch) => switch.typed(),
            _ => {}
        }
    }

    /// What the picker chose for `purpose`.
    pub(crate) fn folders(&mut self, purpose: PickPurpose, paths: &[PathBuf], ctx: &mut Ctx<'_>) {
        match (self, purpose) {
            (Self::NewProject(dialog), PickPurpose::Folders(list)) if dialog.dirs.is_for(list) => {
                dialog.add_paths(paths, ctx);
            }
            (Self::AddDirectory(dialog), PickPurpose::Folders(list))
                if dialog.dirs.is_for(list) =>
            {
                dialog.dirs.add(paths, ctx);
            }
            (Self::Export(dialog), PickPurpose::ExportFolder(input)) => dialog.picked(input, paths),
            (
                Self::Import(dialog),
                PickPurpose::ImportArchive(input) | PickPurpose::ImportRoot(input),
            ) => dialog.picked(input, paths, ctx),
            (
                Self::Settings(panel),
                PickPurpose::ThemeFile(input)
                | PickPurpose::KeysFile(input)
                | PickPurpose::KeysFolder(input),
            ) => panel.picked(input, paths),
            _ => {}
        }
    }

    /// The folder picker for `purpose` gave no answer.
    pub(crate) fn picker_failed(&mut self, purpose: PickPurpose) {
        match (self, purpose) {
            (Self::NewProject(dialog), PickPurpose::Folders(list)) if dialog.dirs.is_for(list) => {
                dialog.picker_failed();
            }
            (Self::AddDirectory(dialog), PickPurpose::Folders(list))
                if dialog.dirs.is_for(list) =>
            {
                dialog.picker_failed();
            }
            (Self::Export(dialog), PickPurpose::ExportFolder(input)) => dialog.picker_failed(input),
            (
                Self::Import(dialog),
                PickPurpose::ImportArchive(input) | PickPurpose::ImportRoot(input),
            ) => dialog.picker_failed(input),
            (
                Self::Settings(panel),
                PickPurpose::ThemeFile(input)
                | PickPurpose::KeysFile(input)
                | PickPurpose::KeysFolder(input),
            ) => panel.picker_failed(input),
            _ => {}
        }
    }

    /// What `path` names.
    pub(crate) fn inspected(&mut self, path: &Path, info: &DirInfo) {
        match self {
            Self::NewProject(dialog) => dialog.inspected(path, info),
            Self::AddDirectory(dialog) => dialog.dirs.inspected(path, info),
            Self::Import(dialog) => dialog.inspected(path, info),
            _ => {}
        }
    }
}

/// `rect` of `width` × `height` centered horizontally in `area`, `top` below its top, kept
/// inside it.
pub(crate) fn placed(area: Rect, size: (u32, u32), top: u32) -> Rect {
    let width = size.0.min(area.width);
    let height = size.1.min(area.height);
    let x = area.x.saturating_add(area.width.saturating_sub(width) / 2);
    let y = area.y.saturating_add(top.min(area.height.saturating_sub(height)));
    Rect::new(x, y, width, height)
}

/// `rect` of `size` with its top-left corner at `anchor`, moved inside `area`.
pub(crate) fn anchored(area: Rect, size: (u32, u32), anchor: Point) -> Rect {
    let width = size.0.min(area.width);
    let height = size.1.min(area.height);
    let x = anchor.x.min(area.right().saturating_sub(width)).max(area.x);
    let y = anchor.y.min(area.bottom().saturating_sub(height)).max(area.y);
    Rect::new(x, y, width, height)
}

#[cfg(test)]
pub(crate) mod tests;
