//! The terminal area's panes (`FR-UI-004`, `docs/09` §4): one [`TerminalView`] per session of
//! the shown layout, laid out by [`geometry`], each attached to its session once its grid size
//! is known and detached when it leaves the layout. Daemon messages go to the pane of their
//! session; the keyboard goes to the focused pane.

use std::hash::{Hash, Hasher as _};

use ferrum_project::{Layout, SessionKey};
use ferrum_proto::{DaemonMessage, ProtoError, SessionId};
use ferrum_render::font::CellMetrics;
use ferrum_render::{Glyphs, Rect, Rgb, Target};

use crate::action::{Action, Direction};
use crate::geometry::inset;
use crate::input::KittyKeyboard;
use crate::layout::panes::{Geometry, Sizes};
use crate::terminal::images::Images;
use crate::terminal::view::changes_rows;
use crate::terminal::{Held, Resolver, TerminalView, Update, WindowFocus};

mod footer;
mod images;

/// Where a dragged session lands on a pane (`docs/09` §2: "left/right/top/bottom/center swap").
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Placement {
    /// In a new split on that side of the pane.
    Beside(Direction),
    /// In the pane's place: the two trade places, or the pane shows it instead.
    Swap,
}

/// How a pane's grid sits in its frame: cell metrics, padding and the focus border (physical).
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct CellLayout {
    pub(crate) metrics: CellMetrics,
    pub(crate) padding: (u32, u32),
    pub(crate) border: u32,
}

/// One pane.
#[derive(Debug)]
pub(crate) struct Pane {
    pub(crate) session: SessionId,
    pub(crate) view: TerminalView,
    /// `Attach` went out for it.
    attached: bool,
    /// The next layout claims the session's size for it: its window has the keyboard.
    claims: bool,
    /// The focus its program was last told about.
    focus: WindowFocus,
    /// It has a frame (not hidden by a zoomed pane).
    shown: bool,
    /// The height of the card its session wants below the rows; `None` while its program runs.
    footer_height: Option<u32>,
    /// Where that card is; empty without one.
    footer: Rect,
}

/// The panes of the shown layout.
#[derive(Debug)]
pub(crate) struct Panes {
    list: Vec<Pane>,
    /// The layout shown; `None`: no pane.
    tree: Option<Layout>,
    pub(crate) geometry: Geometry,
    /// The pane that fills the area, if one is zoomed (`docs/09` §4).
    zoomed: Option<SessionId>,
    resolver: Resolver,
    kitty: KittyKeyboard,
    /// `terminal.link_characters`, for every pane.
    links: ferrum_config::LinkCharacters,
    /// `appearance.chrome`, for every pane.
    chrome: ferrum_config::Chrome,
    minor: Option<u16>,
    images: images::ImagePull,
    /// Sessions whose pane went away while attached: `Detach` goes out with the next layout.
    detached: Vec<SessionId>,
    /// A hash of the frames and dividers last laid out (a change repaints them).
    look: u64,
    /// Whether the window has the keyboard.
    window: WindowFocus,
}

impl Panes {
    /// No panes; new ones get `resolver`'s colors and `kitty`.
    pub(crate) fn new(resolver: Resolver, kitty: KittyKeyboard) -> Self {
        Self {
            list: Vec::new(),
            tree: None,
            geometry: Geometry::default(),
            zoomed: None,
            resolver,
            kitty,
            links: ferrum_config::LinkCharacters::default(),
            chrome: ferrum_config::Chrome::default(),
            minor: None,
            images: images::ImagePull::default(),
            detached: Vec::new(),
            look: 0,
            window: WindowFocus::Unfocused,
        }
    }

    /// Panes cut links out of the text with `links` (`terminal.link_characters`).
    pub(crate) fn with_links(mut self, links: ferrum_config::LinkCharacters) -> Self {
        self.links = links;
        self
    }

    /// Panes draw their marks with `chrome` (`appearance.chrome`).
    pub(crate) fn with_chrome(mut self, chrome: ferrum_config::Chrome) -> Self {
        self.chrome = chrome;
        self
    }

    /// The panes follow changed settings: `resolver` and what [`Self::with_chrome`],
    /// [`Self::with_links`] and [`Self::with_images`] take. Cells are colored when they arrive,
    /// so with other colors the next layout attaches the sessions again for a new screen.
    pub(crate) fn apply_settings(
        &mut self,
        settings: &ferrum_config::Settings,
        resolver: Resolver,
        kitty: KittyKeyboard,
    ) {
        self.set_image_room(settings);
        (self.kitty, self.chrome) = (kitty, settings.appearance.chrome);
        self.links = settings.terminal.link_characters.clone();
        for pane in &mut self.list {
            pane.view.set_kitty(kitty);
            pane.view.set_chrome(self.chrome);
            pane.view.set_link_characters(self.links.clone());
        }
        if self.resolver != resolver {
            self.recolor(resolver);
        }
    }

    /// The panes' background.
    pub(crate) fn background(&self) -> Rgb {
        self.resolver.colors().background
    }

    /// The panes get `background` (the project's tint): when it is another one, the next layout
    /// attaches the sessions again.
    pub(crate) fn set_background(&mut self, background: Rgb) {
        if self.background() != background {
            self.recolor(self.resolver.clone().with_background(background));
        }
    }

    fn recolor(&mut self, resolver: Resolver) {
        self.resolver = resolver;
        for pane in &mut self.list {
            pane.recolor(&self.resolver);
        }
    }

    /// The sessions with a pane.
    pub(crate) fn sessions(&self) -> impl Iterator<Item = SessionId> + '_ {
        self.list.iter().map(|pane| pane.session)
    }

    /// The connection is another one: the next layout attaches every pane again, and nothing is
    /// left to detach. Their text stays until then; their images go, since this daemon numbers
    /// its own from the start again and tells of none that a session does not have.
    pub(crate) fn reconnect(&mut self) {
        self.detached.clear();
        self.images.restart();
        for pane in &mut self.list {
            pane.attached = false;
            pane.view.images = Images::default();
        }
    }

    /// The protocol minor of the daemon, for every pane (see [`TerminalView::set_protocol_minor`]).
    pub(crate) fn set_protocol_minor(&mut self, minor: u16) {
        self.minor = Some(minor);
        self.images.restart();
        self.list.iter_mut().for_each(|pane| pane.view.set_protocol_minor(minor));
    }

    /// The layout shown.
    pub(crate) fn tree(&self) -> Option<&Layout> {
        self.tree.as_ref()
    }

    /// The layout shown, to change in place (a divider being dragged).
    pub(crate) fn tree_mut(&mut self) -> Option<&mut Layout> {
        self.tree.as_mut()
    }

    /// Shows `tree`, or with none the one pane of `focused`: panes of sessions it does not show
    /// go (detached with the next layout), new ones come. A zoom ends when its pane goes or the
    /// set of panes changes.
    pub(crate) fn show(&mut self, tree: Option<&Layout>, focused: Option<SessionId>) {
        let pane = focused.map(|id| Layout::Pane { session: SessionKey(id.0) });
        let tree = tree.or(pane.as_ref());
        if tree == self.tree.as_ref() {
            return;
        }
        let sessions: Vec<SessionId> =
            tree.map(|t| t.sessions().iter().map(|k| SessionId(k.0)).collect()).unwrap_or_default();
        let detached = &mut self.detached;
        let before = self.list.len();
        self.list.retain(|pane| {
            let keep = sessions.contains(&pane.session);
            if !keep && pane.attached {
                detached.push(pane.session);
            }
            keep
        });
        let mut changed = self.list.len() != before;
        for &session in &sessions {
            if self.list.iter().all(|pane| pane.session != session) {
                self.list.push(self.pane(session));
                changed = true;
            }
        }
        if changed || self.zoomed.is_some_and(|z| !sessions.contains(&z)) {
            self.zoomed = None;
        }
        self.tree = tree.cloned();
    }

    fn pane(&self, session: SessionId) -> Pane {
        let mut view = TerminalView::new(self.resolver.clone(), self.kitty);
        let _no_report = view.set_focus(WindowFocus::Unfocused); // nothing attached yet
        view.set_link_characters(self.links.clone());
        view.set_chrome(self.chrome);
        if let Some(minor) = self.minor {
            view.set_protocol_minor(minor);
        }
        Pane {
            session,
            view,
            attached: false,
            claims: false,
            focus: WindowFocus::Unfocused,
            shown: false,
            footer_height: None,
            footer: Rect::default(),
        }
    }

    /// The zoomed pane, if any.
    pub(crate) fn zoomed(&self) -> Option<SessionId> {
        self.zoomed
    }

    /// Zooms the pane of `session`, or ends the zoom (`docs/09` §4: "Zoom pane (toggle)").
    pub(crate) fn toggle_zoom(&mut self, session: SessionId) {
        let shows = self.tree.as_ref().is_some_and(|t| t.contains(SessionKey(session.0)));
        self.zoomed = if self.zoomed.is_some() || !shows { None } else { Some(session) };
    }

    /// Ends a zoom.
    pub(crate) fn end_zoom(&mut self) {
        self.zoomed = None;
    }

    /// Lays the panes out over `area`; sizes the grids (session resizes), attaches the panes
    /// that can be and detaches the ones that went or that a zoom hides. `true` when frames or dividers moved.
    pub(crate) fn lay_out(
        &mut self,
        area: Rect,
        sizes: Sizes,
        cell: CellLayout,
        out: &mut Vec<Action>,
    ) -> bool {
        self.tell_cells(cell.metrics, out);
        self.place(area, sizes);
        // Before the attachments: a session left and shown again since the last layout is in both.
        out.extend(self.detached.drain(..).map(Action::DetachSession));
        self.list.iter_mut().for_each(|pane| pane.shown = false);
        for frame in &self.geometry.frames {
            let Some(pane) = self.list.iter_mut().find(|p| p.session == frame.session) else {
                continue;
            };
            pane.shown = true;
            let rect = pane.take_footer(inset(frame.rect, cell.border, cell.border));
            out.extend(pane.view.set_layout(rect, cell.metrics, cell.padding));
            let Some(viewport) = pane.view.grid_size() else { continue };
            let session = pane.session;
            if !pane.attached {
                pane.attached = true;
                pane.view.attached_at(viewport);
                pane.claims |= self.window == WindowFocus::Focused;
                out.push(Action::AttachSession { session, viewport });
            }
            // The size it was told already, once more: that is how a claim is told.
            if pane.view.has_told(viewport) && std::mem::take(&mut pane.claims) {
                out.push(Action::ResizeSession { session, viewport });
            }
        }
        self.detach_hidden(out);
        self.ask_for_pixels(out); // a pane that went may have left room
        let look = hash_of((&self.geometry.frames, &self.geometry.dividers));
        std::mem::replace(&mut self.look, look) != look
    }

    /// Places the frames and dividers over `area`.
    fn place(&mut self, area: Rect, sizes: Sizes) {
        if let Some(tree) = &self.tree {
            self.geometry.lay_out(tree, area, sizes, self.zoomed);
        } else {
            self.geometry.frames.clear();
            self.geometry.dividers.clear();
        }
    }

    /// Panes a zoom hides are detached and drop their rows (`docs/03` §3 rule 2: "Hidden
    /// sessions cost the UI nothing"); the next layout that shows them attaches them again.
    fn detach_hidden(&mut self, out: &mut Vec<Action>) {
        for pane in self.list.iter_mut().filter(|pane| !pane.shown && pane.attached) {
            pane.attached = false;
            pane.view.clear();
            out.push(Action::DetachSession(pane.session));
        }
    }

    /// Tells each pane's program whether it has the focus: the pane of `focused` while the
    /// window has it (`FR-TERM-017`: the others show a hollow cursor and get focus-out).
    pub(crate) fn sync_focus(
        &mut self,
        focused: Option<SessionId>,
        window: WindowFocus,
        out: &mut Vec<Action>,
    ) {
        let gets_keys = window == WindowFocus::Focused
            && self.list.iter().any(|p| Some(p.session) == focused && p.focus != window);
        self.window = window;
        for pane in &mut self.list {
            // One not told yet goes with the keyboard, which another window may have by then.
            pane.claims = window == WindowFocus::Focused && (pane.claims || gets_keys);
            let focus = if Some(pane.session) == focused { window } else { WindowFocus::Unfocused };
            if pane.focus != focus {
                pane.focus = focus;
                out.extend(pane.view.set_focus(focus));
            }
        }
    }

    /// The view of `session`'s pane.
    pub(crate) fn view(&self, session: SessionId) -> Option<&TerminalView> {
        self.list.iter().find(|pane| pane.session == session).map(|pane| &pane.view)
    }

    /// The view of `session`'s pane, to change.
    pub(crate) fn view_mut(&mut self, session: SessionId) -> Option<&mut TerminalView> {
        self.list.iter_mut().find(|pane| pane.session == session).map(|pane| &mut pane.view)
    }

    /// Every pane's session and view.
    pub(crate) fn views_mut(&mut self) -> impl Iterator<Item = (SessionId, &mut TerminalView)> {
        self.list.iter_mut().map(|pane| (pane.session, &mut pane.view))
    }

    /// The views on screen.
    pub(crate) fn shown(&self) -> impl Iterator<Item = &TerminalView> {
        self.list.iter().filter(|pane| pane.shown).map(|pane| &pane.view)
    }

    /// Applies a daemon message to its session's pane: `true` when a frame is needed. A pane
    /// whose cache went stale is attached again with the next layout; a history that moved is
    /// asked for again (`Action::Scroll`).
    ///
    /// # Errors
    /// [`ProtoError`] for a malformed row.
    pub(crate) fn apply(
        &mut self,
        message: &DaemonMessage,
        out: &mut Vec<Action>,
    ) -> Result<bool, ProtoError> {
        if let Some(needs_frame) = self.image_message(message, out) {
            return Ok(needs_frame);
        }
        let Some(session) = session_of(message) else { return Ok(false) };
        let Some(pane) = self.list.iter_mut().find(|pane| pane.session == session) else {
            return Ok(false);
        };
        Ok(match pane.view.apply(message)? {
            Update::Redraw => true,
            Update::None => false,
            Update::Reattach => {
                pane.attached = false;
                out.push(Action::Redraw);
                false
            }
            Update::Rescroll(offset) => {
                out.push(Action::Scroll { session, offset });
                false
            }
        })
    }

    /// Paints the shown panes; their damage goes to `damage`.
    pub(crate) fn paint(
        &mut self,
        glyphs: &mut Glyphs,
        target: &mut Target<'_>,
        held: Held,
        damage: &mut Vec<Rect>,
    ) {
        for pane in self.list.iter_mut().filter(|pane| pane.shown) {
            damage.extend_from_slice(pane.view.paint(glyphs, target, held));
        }
    }

    /// The frame just painted was not presented.
    pub(crate) fn drop_last(&mut self) {
        self.list.iter_mut().filter(|pane| pane.shown).for_each(|pane| pane.view.drop_last());
    }
}

/// The session whose text `message` changes: a new screen, or a frame that is more than a cursor.
pub(crate) fn session_with_new_text(message: &DaemonMessage) -> Option<SessionId> {
    match message {
        DaemonMessage::Snapshot(_) => session_of(message),
        DaemonMessage::Damage(_) if changes_rows(message) => session_of(message),
        _ => None,
    }
}

/// The session a message is about, for the messages a pane takes.
pub fn session_of(message: &DaemonMessage) -> Option<SessionId> {
    match message {
        DaemonMessage::Snapshot(snapshot) => Some(snapshot.session_id),
        DaemonMessage::Damage(damage) => Some(damage.session_id),
        DaemonMessage::Rows { session_id, .. }
        | DaemonMessage::HistoryWindow { session_id, .. }
        | DaemonMessage::Selection { session_id, .. }
        | DaemonMessage::ScreenTop { session_id, .. } => Some(*session_id),
        _ => None,
    }
}

fn hash_of(value: impl Hash) -> u64 {
    let mut hasher = std::hash::DefaultHasher::new();
    value.hash(&mut hasher);
    hasher.finish()
}

#[cfg(test)]
mod tests;
