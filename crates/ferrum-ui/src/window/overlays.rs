//! What the window draws over its regions (`docs/09` §2, §3, §6): the overlay open (menu,
//! picker, dialogs, quick switch), the session tooltip and the empty state's card; opening and
//! closing them, giving them the events first, and painting them last. Closing one, or one
//! changing its rectangle (a menu shrinking to its confirmation, a dialog losing a row),
//! repaints the whole window, since it covered parts of other regions. Overlays are laid out
//! on open, after their events and when the window or the model changes, never in `paint`.

use std::path::PathBuf;

use ferrum_proto::SessionId;
use ferrum_render::{Rect, Rgb};

use super::{Layers, WindowView};
use crate::action::Action;
use crate::draw::Canvas;
use crate::edit::settings::{SettingsNews, SettingsRequest};
use crate::edit::{DirInfo, PickPurpose};
use crate::geometry::Point;
use crate::input::{KeyEvent, KeyState};
use crate::overlay::{
    CloseWindow, Ctx, Frame, Menu, NewProjectDialog, Overlay, QuickSwitch, Reply, SWATCHES,
    SettingsPanel,
};
use crate::widgets::sidebar::{Place, SidebarRow};

/// The theme colors offered as project colors: ANSI 1–6 and 9–14 ([`SWATCHES`]).
const SWATCH_INDICES: [usize; SWATCHES] = [1, 2, 3, 4, 5, 6, 9, 10, 11, 12, 13, 14];

impl WindowView {
    pub(super) fn overlay_frame(&self) -> Frame<'_> {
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

    /// Opens `overlay` over a dialog that is open and in place of any other one, laid out at once
    /// for hit tests.
    pub(super) fn open(&mut self, mut overlay: Overlay) {
        self.cancel_sidebar_press();
        self.set_focus(None);
        self.hide_tooltip();
        if let Some(view) = self.focused_view() {
            let _dropped = view.end_pick(); // the overlay has the keyboard
        }
        overlay.layout(&self.overlay_frame(), &self.model);
        self.cover(overlay);
    }

    /// Asks what becomes of the `running` sessions when the window closes; `None` while there is
    /// no connection to count them.
    pub fn ask_to_close(&mut self, running: Option<usize>) {
        self.open(Overlay::CloseWindow(Box::new(CloseWindow::new(running))));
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

    /// Closes a confirmation about, or the menu of, a session that is gone. One of a daemon whose
    /// connection ended is closed by [`Self::disconnected`]: its number may come again.
    pub(super) fn close_orphan_dialog(&mut self) {
        let gone = |overlay: &Overlay| match overlay {
            Overlay::Confirm(dialog) => Some(dialog.session()),
            Overlay::Menu(menu) => menu.session(),
            _ => None,
        };
        let sessions: Vec<SessionId> = self.overlays().filter_map(|open| gone(open)).collect();
        for session in sessions {
            if self.model.session(session).is_none() {
                self.close_where(|overlay| gone(overlay) == Some(session));
            }
        }
    }

    fn reply(&mut self, reply: Reply, out: &mut Vec<Action>) {
        match reply {
            Reply::Keep => self.layout_overlay(),
            Reply::Refuse(notice) => self.notify(&notice),
            Reply::Close => self.close_overlay(),
            Reply::Replace(next) => {
                self.layers.overlay = None;
                self.open(*next);
            }
            Reply::Paste { session, text } => {
                self.close_overlay();
                self.send_text(session, &text, out);
            }
            Reply::Run(command) => {
                self.close_overlay();
                self.command(command, out);
            }
            Reply::OnSession(command, session) => {
                self.close_overlay();
                self.session_command(command, session, out);
            }
            Reply::EndZoom => {
                self.close_overlay();
                self.end_zoom(out);
            }
            Reply::ShowBeside(session) => {
                self.close_overlay();
                self.show_beside(session, out);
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
        let before = self.overlays().count();
        let is_taken = self.with_overlay(out, |overlay, ctx| overlay.key(event, ctx));
        if self.overlays().count() < before && event.state != KeyState::Released {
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
        if self.layers.empty.pressed.take().is_some()
            | self.ended.state.pressed.take().is_some()
            | self.set_aside.state.pressed.take().is_some()
        {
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
            super::known_limits(self.settings.limits, self.minor),
        ))));
    }

    /// Opens the quick switch (`FR-PROJ-006`).
    pub fn open_quick_switch(&mut self) {
        self.open(Overlay::QuickSwitch(QuickSwitch::default()));
    }

    /// Opens the command palette (`FR-UI-006`).
    pub fn open_palette(&mut self) {
        let session = self.model.focused.map(|session| (session, self.settings.name_chars));
        let palette = QuickSwitch::palette(self.platform, &self.keymap, session);
        self.open(Overlay::QuickSwitch(palette));
    }

    /// Opens the settings (`docs/09` §8) with the values and shortcuts in force; open already, they
    /// stay as they are.
    pub fn open_settings(
        &mut self,
        settings: &ferrum_config::Settings,
        bindings: &ferrum_config::Keybindings,
        out: &mut Vec<Action>,
    ) {
        if self.uncover_settings() {
            return out.push(Action::Redraw);
        }
        if let Some(mut panel) = SettingsPanel::new(self.platform, settings, bindings) {
            panel.set_theme_fonts(&self.theme.fonts);
            self.open(Overlay::Settings(Box::new(panel)));
            out.push(Action::Settings(SettingsRequest::Catalog));
            out.push(Action::Redraw);
        }
    }

    /// What came of a request of the settings; nothing when they are closed.
    pub fn settings_news(&mut self, news: SettingsNews) {
        if let Some(panel) = self.layers.settings_panel() {
            panel.news(news);
        }
        self.layout_overlay();
    }

    /// Shows `settings` and `bindings` on the open settings, which may show a change that is not
    /// in force.
    pub fn refresh_settings(
        &mut self,
        settings: &ferrum_config::Settings,
        bindings: &ferrum_config::Keybindings,
    ) {
        if let Some(panel) = self.layers.settings_panel() {
            panel.refresh(settings, bindings);
            self.layout_overlay();
        }
    }

    /// Opens the settings at the profile `name`, or at the profiles when none has it.
    pub fn open_profile(
        &mut self,
        (settings, bindings): (&ferrum_config::Settings, &ferrum_config::Keybindings),
        name: Option<&str>,
        out: &mut Vec<Action>,
    ) {
        self.open_settings(settings, bindings, out);
        if let Some(Overlay::Settings(panel)) = self.layers.overlay.as_mut() {
            panel.show_profile(name);
        }
        self.layout_overlay();
    }

    /// Whether the settings are open.
    pub fn is_in_settings(&mut self) -> bool {
        self.layers.settings_panel().is_some()
    }

    /// Whether the next keys are a new shortcut: they come as they are then, also the ones a
    /// setting would turn into characters (`terminal.option_as_alt`).
    pub fn is_capturing_keys(&self) -> bool {
        matches!(&self.layers.overlay, Some(Overlay::Settings(panel)) if panel.is_capturing())
    }

    /// Opens the menu of the project or session of `row` at `anchor`.
    pub(super) fn open_menu(&mut self, row: SidebarRow, anchor: Point) {
        let (SidebarRow::Project(index) | SidebarRow::Session(index, _)) = row else { return };
        let Some(project) = self.model.projects.get(index) else { return };
        let mut menu = Menu::new(project.clone(), anchor, self.protocol);
        if let SidebarRow::Session(_, at) = row {
            let Some(session) = project.sessions.get(at).map(|session| session.id) else { return };
            menu = menu.of_session((session, self.menu_pane(session)), |command| {
                self.keymap.text_of(command, self.platform)
            });
        }
        self.open(Overlay::Menu(menu));
    }

    /// Opens the menu of `row` below it (the keyboard's way: the Menu key, `Shift+F10` or the
    /// `project_menu` command).
    pub(super) fn open_menu_at_row(&mut self, row: SidebarRow) {
        let place = self.sidebar_place();
        let rect = self.sidebar.rect_of(&self.model, place, row);
        let anchor =
            rect.map_or(Point::new(place.area.x, place.area.y), |r| Point::new(r.x, r.bottom()));
        self.open_menu(row, anchor);
    }

    /// The folder or archive picker answered for `purpose` (empty: cancelled).
    pub fn folders_picked(
        &mut self,
        purpose: PickPurpose,
        paths: &[PathBuf],
        out: &mut Vec<Action>,
    ) {
        let platform = self.platform;
        for overlay in self.overlays() {
            overlay.folders(purpose, paths, &mut Ctx { platform, out });
        }
        self.reply(Reply::Keep, out);
    }

    /// The folder picker for `purpose` gave no answer (it could not start, failed or one was
    /// already open): the dialog says to type the path (ADR 0025 decision 3).
    pub fn picker_failed(&mut self, purpose: PickPurpose, out: &mut Vec<Action>) {
        self.overlays().for_each(|overlay| overlay.picker_failed(purpose));
        self.reply(Reply::Keep, out);
    }

    /// What paths name, as asked by [`Action::InspectPaths`].
    pub fn paths_inspected(&mut self, results: &[(PathBuf, DirInfo)]) {
        for overlay in self.overlays() {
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
}

/// Paints the card, the overlay and the tooltip over the regions painted before, adding them to
/// `damage`.
pub(super) fn paint_layers(layers: &Layers, canvas: &mut Canvas<'_, '_>, damage: &mut Vec<Rect>) {
    if let Some(overlay) = &layers.overlay {
        overlay.paint(canvas);
        damage.push(overlay.rect());
    }
    if let Some((tooltip, rect)) = &layers.tooltip {
        tooltip.paint(canvas, *rect);
        damage.push(*rect);
    }
}
