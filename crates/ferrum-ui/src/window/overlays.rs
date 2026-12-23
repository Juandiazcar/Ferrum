//! What the window draws over its regions (`docs/09` §2, §3, §6): the overlay open (menu,
//! picker, dialogs, quick switch), the session tooltip and the empty state's card; opening and
//! closing them, giving them the events first, and painting them last. Closing one, or one
//! changing its rectangle (a menu shrinking to its confirmation, a dialog losing a row),
//! repaints the whole window, since it covered parts of other regions. Overlays are laid out
//! on open, after their events and when the window or the model changes, never in `paint`.

use std::path::PathBuf;

use ferrum_render::{Rect, Rgb};

use super::{Layers, WindowView};
use crate::action::Action;
use crate::draw::Canvas;
use crate::edit::{DirInfo, PickPurpose};
use crate::geometry::Point;
use crate::input::{KeyEvent, KeyState};
use crate::overlay::{Ctx, Frame, Menu, NewProjectDialog, Overlay, QuickSwitch, Reply, SWATCHES};
use crate::widgets::empty::{self, Card, EmptyButton};
use crate::widgets::sidebar::{Place, SidebarRow};
use crate::widgets::tooltip::Tooltip;

/// The theme colors offered as project colors: ANSI 1–6 and 9–14 ([`SWATCHES`]).
const SWATCH_INDICES: [usize; SWATCHES] = [1, 2, 3, 4, 5, 6, 9, 10, 11, 12, 13, 14];

impl WindowView {
    fn overlay_frame(&self) -> Frame<'_> {
        let palette = &self.theme.terminal.palette;
        let swatches = SWATCH_INDICES.map(|i| palette.get(i).copied().unwrap_or(Rgb::BLACK));
        let area = Rect {
            y: self.layout.sidebar.y,
            height: self.layout.sidebar.height,
            ..self.layout.window
        };
        Frame {
            area,
            scale: self.spec.scale,
            row: self.row_height(),
            text: &self.text,
            metrics: self.settings.chrome,
            swatches,
        }
    }

    pub(super) fn sidebar_place(&self) -> Place {
        Place { area: self.layout.sidebar, height: self.row_height() }
    }

    /// Opens `overlay` in place of any other, laid out at once for hit tests.
    pub(super) fn open(&mut self, mut overlay: Overlay) {
        self.cancel_sidebar_press();
        self.set_focus(None);
        self.hide_tooltip();
        if let Some(view) = self.focused_view() {
            let _dropped = view.end_pick(); // the overlay has the keyboard
        }
        overlay.layout(&self.overlay_frame(), &self.model);
        self.layers.overlay = Some(overlay);
    }

    /// Lays the overlay out again (its input, the window or the model changed); when its
    /// rectangle changed, what it covered before is repainted.
    pub(super) fn layout_overlay(&mut self) {
        if let Some(mut overlay) = self.layers.overlay.take() {
            let before = overlay.rect();
            overlay.layout(&self.overlay_frame(), &self.model);
            if overlay.rect() != before {
                self.layers.repaint_all = true;
            }
            self.layers.overlay = Some(overlay);
        }
    }

    pub(super) fn close_overlay(&mut self) {
        if self.layers.overlay.take().is_some() {
            self.layers.repaint_all = true;
        }
    }

    /// Closes a confirmation about a session that is gone (closed, or its daemon's connection
    /// ended: another daemon numbers its sessions from 1 again).
    pub(super) fn close_orphan_dialog(&mut self) {
        if let Some(Overlay::Confirm(dialog)) = &self.layers.overlay
            && self.model.session(dialog.session()).is_none()
        {
            self.close_overlay();
        }
    }

    fn reply(&mut self, reply: Reply, out: &mut Vec<Action>) {
        match reply {
            Reply::Keep => self.layout_overlay(),
            Reply::Close => self.close_overlay(),
            Reply::Replace(next) => {
                self.close_overlay();
                self.open(*next);
            }
            Reply::Paste { session, text } => {
                self.close_overlay();
                self.send_text(session, &text, out);
            }
            Reply::RenameProject(project) => {
                self.close_overlay();
                let index = self.model.projects.iter().position(|p| p.id == project);
                if let Some(index) = index {
                    let chars = self.settings.name_chars;
                    let _renaming =
                        self.sidebar.start_rename(&self.model, SidebarRow::Project(index), chars);
                }
            }
        }
        out.push(Action::Redraw);
    }

    /// Runs `event` on the overlay; `false` when there is none.
    pub(super) fn with_overlay(
        &mut self,
        out: &mut Vec<Action>,
        event: impl FnOnce(&mut Overlay, &mut Ctx<'_>) -> Reply,
    ) -> bool {
        let Some(mut overlay) = self.layers.overlay.take() else { return false };
        let mut ctx = Ctx { platform: self.platform, out };
        let reply = event(&mut overlay, &mut ctx);
        self.layers.overlay = Some(overlay);
        self.reply(reply, out);
        true
    }

    /// A key for the overlay; `false` when none is open. The key that closes it is still held: its
    /// repeats and its release are for nothing under it.
    pub(super) fn overlay_key(&mut self, event: &KeyEvent<'_>, out: &mut Vec<Action>) -> bool {
        let is_taken = self.with_overlay(out, |overlay, ctx| overlay.key(event, ctx));
        if is_taken && self.layers.overlay.is_none() && event.state != KeyState::Released {
            self.held_key = Some(event.key);
        }
        is_taken
    }

    /// A left press for the overlay; `false` when none is open. Outside a menu it closes it;
    /// outside a dialog it does nothing.
    pub(super) fn overlay_press(&mut self, point: Point, out: &mut Vec<Action>) -> bool {
        let Some(overlay) = &self.layers.overlay else { return false };
        if point.is_in(overlay.rect()) {
            return self.with_overlay(out, |overlay, ctx| overlay.click(point, ctx));
        }
        if overlay.closes_outside() {
            self.close_overlay();
            out.push(Action::Redraw);
        }
        true
    }

    /// The pointer moved over the overlay; `false` when none is open.
    pub(super) fn overlay_hover(&mut self, point: Point, out: &mut Vec<Action>) -> bool {
        let Some(overlay) = self.layers.overlay.as_mut() else { return false };
        if overlay.hover(point) {
            out.push(Action::Redraw);
        }
        true
    }

    /// The left button went up: the overlay's held control, or the empty state's, lets go.
    pub(super) fn overlay_release(&mut self, out: &mut Vec<Action>) {
        if self.layers.empty.pressed.take().is_some() {
            out.push(Action::Redraw);
        }
        if let Some(overlay) = self.layers.overlay.as_mut()
            && overlay.release()
        {
            out.push(Action::Redraw);
        }
    }

    /// The wheel turned over the overlay; `false` when none is open there.
    pub(super) fn overlay_wheel(
        &mut self,
        pixels: i32,
        point: Point,
        out: &mut Vec<Action>,
    ) -> bool {
        let Some(overlay) = self.layers.overlay.as_mut().filter(|o| point.is_in(o.rect())) else {
            return false;
        };
        if overlay.wheel(pixels, point) {
            self.layout_overlay();
            out.push(Action::Redraw);
        }
        true
    }

    /// Opens the new-project dialog (`＋ New project`, the *New project* command).
    pub fn open_new_project(&mut self) {
        let color = self.theme.chrome.accent;
        self.open(Overlay::NewProject(Box::new(NewProjectDialog::new(
            color,
            self.settings.name_chars,
        ))));
    }

    /// Opens the quick switch (`FR-PROJ-006`).
    pub fn open_quick_switch(&mut self) {
        self.open(Overlay::QuickSwitch(QuickSwitch::default()));
    }

    /// Opens project `index`'s menu at `anchor`.
    pub(super) fn open_menu(&mut self, index: usize, anchor: Point) {
        if let Some(project) = self.model.projects.get(index) {
            self.open(Overlay::Menu(Menu::new(project.clone(), anchor, self.protocol)));
        }
    }

    /// Opens project `index`'s menu below its header (the keyboard's way: the Menu key,
    /// `Shift+F10` or the `project_menu` command).
    pub(super) fn open_menu_at_header(&mut self, index: usize) {
        let place = self.sidebar_place();
        let rect = self.sidebar.rect_of(&self.model, place, SidebarRow::Project(index));
        let anchor =
            rect.map_or(Point::new(place.area.x, place.area.y), |r| Point::new(r.x, r.bottom()));
        self.open_menu(index, anchor);
    }

    /// The folder or archive picker answered for `purpose` (empty: cancelled).
    pub fn folders_picked(
        &mut self,
        purpose: PickPurpose,
        paths: &[PathBuf],
        out: &mut Vec<Action>,
    ) {
        let _open = self.with_overlay(out, |overlay, ctx| {
            overlay.folders(purpose, paths, ctx);
            Reply::Keep
        });
    }

    /// The folder picker for `purpose` gave no answer (it could not start, failed or one was
    /// already open): the dialog says to type the path (ADR 0025 decision 3).
    pub fn picker_failed(&mut self, purpose: PickPurpose, out: &mut Vec<Action>) {
        let _open = self.with_overlay(out, |overlay, _| {
            overlay.picker_failed(purpose);
            Reply::Keep
        });
    }

    /// What paths name, as asked by [`Action::InspectPaths`].
    pub fn paths_inspected(&mut self, results: &[(PathBuf, DirInfo)]) {
        if let Some(overlay) = self.layers.overlay.as_mut() {
            for (path, info) in results {
                overlay.inspected(path, info);
            }
        }
        self.layout_overlay();
    }

    /// Paths were dropped on the window at `at` (physical pixels in the window; `None` when
    /// the platform did not tell, then the pointer's last known place counts): over the
    /// sidebar they start a new project (`FR-PROJ-002`, `docs/09` §3: "drop one/more folders
    /// on the sidebar"); over a pane, with no dialog open, they are pasted into its session
    /// (`FR-UI-010`, [`Action::DropOnPane`]); elsewhere, over another dialog's window, or with no
    /// place at all, the drop is not taken.
    pub fn drop_paths(&mut self, paths: &[PathBuf], at: Option<Point>, out: &mut Vec<Action>) {
        let at = at.or(self.pointer);
        let pane = at.and_then(|point| self.pane_at(point));
        if let Some(session) = pane.filter(|_| self.layers.overlay.is_none()) {
            // `FR-UI-010`: the shell-quoted paths are pasted into the pane under the drop.
            return out.push(Action::DropOnPane { session, paths: paths.to_vec() });
        }
        if !at.is_some_and(|point| point.is_in(self.layout.sidebar)) {
            return;
        }
        match &self.layers.overlay {
            Some(Overlay::NewProject(_)) => {}
            Some(dialog) if !dialog.closes_outside() => return, // modal: what it holds stays
            _ => self.open_new_project(),
        }
        let _open = self.with_overlay(out, |overlay, ctx| {
            if let Overlay::NewProject(dialog) = overlay {
                dialog.add_paths(paths, ctx);
            }
            Reply::Keep
        });
    }

    /// The timer of [`Action::StartTimer`] fired, `now` being seconds since the Unix epoch:
    /// shows the tooltip of the session the pointer still rests on; `true` when a frame is
    /// needed.
    pub fn timer(&mut self, now: u64) -> bool {
        let Some(session) = self.layers.tooltip_pending.take() else { return false };
        let Some(SidebarRow::Session(project, index)) = self.sidebar.hovered() else {
            return false;
        };
        let Some(entry) = self.model.projects.get(project).and_then(|p| p.sessions.get(index))
        else {
            return false;
        };
        if entry.id != session || self.layers.overlay.is_some() {
            return false;
        }
        let place = self.sidebar_place();
        let Some(row) =
            self.sidebar.rect_of(&self.model, place, SidebarRow::Session(project, index))
        else {
            return false;
        };
        let tooltip = Tooltip::new(entry, Point::new(row.right(), row.y), now);
        let rect = tooltip.rect(self.overlay_frame().area, self.spec.scale, &self.text);
        self.layers.tooltip = Some((tooltip, rect));
        true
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

    /// The empty state's card and buttons, while there is no project (`docs/09` §2).
    pub(super) fn empty_card(&self) -> Option<Card> {
        (self.model.is_connected && self.model.projects.is_empty()).then(|| {
            empty::layout(self.layout.terminal, self.spec.scale, &self.text, self.row_height())
        })
    }

    /// A press on the empty state's card; `false` when it is not there.
    pub(super) fn empty_press(&mut self, point: Point, out: &mut Vec<Action>) -> bool {
        let Some((_, buttons)) = self.empty_card() else { return false };
        let Some(button) = empty::hit(&buttons, point) else { return false };
        self.layers.empty.pressed = Some(button);
        self.empty_activate(button, out);
        true
    }

    /// A click (or `Enter`/`Space`) on an empty state's button.
    pub(super) fn empty_activate(&mut self, button: EmptyButton, out: &mut Vec<Action>) {
        match button {
            EmptyButton::ChooseFolders => {
                self.open_new_project();
                let _open = self.with_overlay(out, |overlay, ctx| {
                    if let Overlay::NewProject(dialog) = overlay {
                        dialog.choose_folders(ctx);
                    }
                    Reply::Keep
                });
            }
            EmptyButton::QuickTerminal => out.push(Action::QuickTerminal),
        }
    }

    /// The pointer moved over the empty state's card.
    pub(super) fn hover_empty(&mut self, point: Point, out: &mut Vec<Action>) {
        let hovered = self.empty_card().and_then(|(_, buttons)| empty::hit(&buttons, point));
        if hovered != self.layers.empty.hovered {
            self.layers.empty.hovered = hovered;
            out.push(Action::Redraw);
        }
    }
}

/// Paints the card, the overlay and the tooltip over the regions painted before, adding them to
/// `damage`.
pub(super) fn paint_layers(
    layers: &Layers,
    card: Option<Card>,
    canvas: &mut Canvas<'_, '_>,
    damage: &mut Vec<Rect>,
) {
    if let Some(card) = card {
        empty::paint(canvas, card, layers.empty);
        damage.push(card.0);
    }
    if let Some(overlay) = &layers.overlay {
        overlay.paint(canvas);
        damage.push(overlay.rect());
    }
    if let Some((tooltip, rect)) = &layers.tooltip {
        tooltip.paint(canvas, *rect);
        damage.push(*rect);
    }
}
