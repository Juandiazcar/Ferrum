//! Painting the window: each chrome region repaints only when its look differs from what the
//! buffer of that age holds ([`RegionHistory`](crate::widgets::RegionHistory)), and the terminal
//! pane repaints only changed rows (`docs/02` §6).

use std::hash::{DefaultHasher, Hash, Hasher as _};

use ferrum_proto::SessionId;
use ferrum_render::{Glyphs, Rect, Target};

use super::WindowView;
use super::ended::Ended;
use crate::draw::{Canvas, TextSize, TextStyleSpec};
use crate::layout::SidebarMode;
use crate::strings;
use crate::terminal::{Held, TerminalView};
use crate::tokens;
use crate::widgets::RegionHistory;
use crate::widgets::ended::Details;
use crate::widgets::form::{self, ButtonLook, Look, Pointer};
use crate::widgets::sidebar::{Beat, Place, row_height};
use crate::widgets::status_bar::StatusBar;

/// A chrome region with its own damage history.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Region {
    Titlebar,
    Sidebar,
    /// The dots of the sidebar that beat (`FR-UI-015`).
    Beats,
    Status,
    /// The background while no pane is shown.
    NoPane,
    /// The panes' borders (the focused one's accent) and the dividers.
    PaneBorder,
    /// The window's 1 px border.
    WindowBorder,
    /// The cards of ended sessions.
    Ended,
    /// The panel with the whole text of one of them.
    Details,
    /// The `…` of a pane.
    More,
    /// The notification of files set aside.
    SetAside,
}

/// How many chrome regions there are: one past the last one's index.
pub(super) const REGIONS: usize = Region::SetAside as usize + 1;

impl Region {
    const ALL: [Self; REGIONS] = [
        Self::Titlebar,
        Self::Sidebar,
        Self::Beats,
        Self::Status,
        Self::NoPane,
        Self::PaneBorder,
        Self::WindowBorder,
        Self::Ended,
        Self::Details,
        Self::More,
        Self::SetAside,
    ];
}

/// Which regions a frame repaints.
#[derive(Debug, Clone, Copy)]
struct Repaint([bool; REGIONS]);

impl Repaint {
    fn has(self, region: Region) -> bool {
        self.0.get(region as usize).copied().unwrap_or(true)
    }
}

impl WindowView {
    /// Paints the window into `target` (the window buffer, whose age is `buffer_age`, 0 when
    /// unknown) and returns the rectangles that differ from the frame painted before, or from what
    /// the buffer held. With none the frame must not be presented; when it cannot be, call
    /// [`frame_lost`](Self::frame_lost).
    pub fn paint(
        &mut self,
        glyphs: &mut Glyphs,
        target: &mut Target<'_>,
        buffer_age: u8,
    ) -> &[Rect] {
        self.damage.clear();
        if std::mem::take(&mut self.layers.repaint_all) {
            self.layers.since_repaint = 0;
        }
        let is_unknown = buffer_age > self.layers.since_repaint || self.has_panel();
        let buffer_age = if is_unknown { 0 } else { buffer_age };
        let (over_panes, nothing) = (self.over_panes(), DefaultHasher::new().finish());
        let moved = self.layers.over_panes.record_over(buffer_age, over_panes, nothing);
        // Apart from the rest: a scrollbar that appears beside the `…` covers no trace either.
        let more = self.more_button().map_or(nothing, |(_, rect)| hash_of(rect));
        let moved = self.layers.more.record_over(buffer_age, more, nothing) || moved;
        let buffer_age = if moved { 0 } else { buffer_age };
        let repaint = self.regions_to_repaint(glyphs.generation(), buffer_age);
        let more = self.more_button();
        self.paint_bars(glyphs, target, repaint);
        self.paint_window_border(target, repaint);
        if self.panes.geometry.frames.is_empty() {
            if repaint.has(Region::NoPane) {
                target.fill(self.layout.terminal, self.panes.background());
                self.damage.push(self.layout.terminal);
            }
        } else {
            // The shake moves the border over the padding, which is the pane's to paint.
            let has_borders = repaint.has(Region::PaneBorder) || self.pane_state.refusal.is_some();
            let covered = if self.covers_text() {
                self.layout.terminal
            } else {
                more.map_or(Rect::default(), |(_, rect)| rect)
            };
            let held = Held { age: buffer_age, covered };
            self.panes.paint(glyphs, target, held, &mut self.damage);
            if has_borders {
                self.paint_pane_borders(target);
            }
            self.paint_drop_zone(target);
        }
        self.paint_over_regions(glyphs, target, repaint);
        self.count_frame();
        &self.damage
    }

    /// Paints what lies over the regions, from the bottom up: a card when it looks different or
    /// something was painted under it in this frame, the rest always.
    fn paint_over_regions(
        &mut self,
        glyphs: &mut Glyphs,
        target: &mut Target<'_>,
        repaint: Repaint,
    ) {
        let empty = self.empty_card();
        let details = self.ended_details().map(|(card, details)| (card.session(), details));
        let more = self.more_button();
        let mut canvas = Canvas {
            target,
            glyphs,
            tiles: &mut self.tiles,
            text: &self.text,
            scale: self.spec.scale,
            theme: &self.theme,
            metrics: self.settings.chrome,
        };
        for view in self.panes.shown() {
            view.paint_over(&mut canvas, &mut self.damage);
        }
        paint_ended((&self.ended, details), repaint, &mut canvas, &mut self.damage);
        if let Some(panel) = &self.search.bar {
            panel.paint(&mut canvas);
            self.damage.push(panel.rect());
        }
        if let Some((session, rect)) = more
            && (repaint.has(Region::More) || is_touched(&self.damage, rect))
        {
            let background =
                self.panes.view(session).map_or(self.panes.background(), TerminalView::background);
            canvas.fill(rect, background); // for the round corners, painted again
            let pointer = if self.pane_state.is_on_more { Pointer::Over } else { Pointer::Away };
            form::button(
                &mut canvas,
                rect,
                strings::MORE,
                Look { base: ButtonLook::Plain, pointer },
            );
            self.damage.push(rect);
        }
        if let Some(card) = &self.set_aside.card
            && (repaint.has(Region::SetAside) || is_touched(&self.damage, card.rect()))
        {
            card.paint(&mut canvas, &self.set_aside.state);
            self.damage.push(card.rect());
        }
        if let Some(card) = empty
            && (repaint.has(Region::NoPane) || is_touched(&self.damage, card.0))
        {
            crate::widgets::empty::paint(&mut canvas, card, self.layers.empty);
            self.damage.push(card.0);
        }
        super::overlays::paint_layers(&self.layers, &mut canvas, &mut self.damage);
    }

    /// Whether a panel lies over the regions whose round corners blend with what is under them,
    /// which must be painted again with it. What lies over a terminal has a background of its own.
    fn has_panel(&self) -> bool {
        self.layers.overlay.is_some() || self.layers.tooltip.is_some()
    }

    /// Counts the frame just painted, unless it has no damage: such a frame is not presented, so
    /// the ages of the buffers do not count it either.
    fn count_frame(&mut self) {
        if self.damage.iter().any(|rect| !rect.is_empty()) {
            self.layers.since_repaint = self.layers.since_repaint.saturating_add(1);
            return;
        }
        self.regions.iter_mut().for_each(RegionHistory::drop_last);
        self.layers.over_panes.drop_last();
        self.layers.more.drop_last();
        self.panes.drop_last();
    }

    /// The frame just painted could not be presented: the next one repaints everything.
    pub fn frame_lost(&mut self) {
        self.layers.repaint_all = true;
    }

    /// Paints the titlebar, the sidebar and the status bar where they changed.
    fn paint_bars(&mut self, glyphs: &mut Glyphs, target: &mut Target<'_>, repaint: Repaint) {
        let (layout, covers) = (self.layout, self.sidebar_covers());
        let (pass_through, status) = self.status_parts();
        let pointer = self.pass_through_pointer();
        let mut canvas = Canvas {
            target,
            glyphs,
            tiles: &mut self.tiles,
            text: &self.text,
            scale: self.spec.scale,
            theme: &self.theme,
            metrics: self.settings.chrome,
        };
        if repaint.has(Region::Titlebar) && layout.titlebar.height > 0 {
            let project = self.model.shown_project().map(|p| p.name.as_str()).unwrap_or_default();
            self.titlebar.paint(&mut canvas, layout.titlebar, project, self.spec.state);
            self.damage.push(layout.titlebar);
        }
        let height = row_height(self.settings.density, &self.settings.chrome, self.spec.scale);
        let place = Place { area: layout.sidebar, height };
        if repaint.has(Region::Sidebar) {
            self.sidebar.paint(&mut canvas, place, &self.model, self.spec.sidebar);
            self.damage.push(layout.sidebar);
        } else if repaint.has(Region::Beats) && self.spec.sidebar != SidebarMode::Rail {
            // One that is covered stays: when it can be seen again, all is painted.
            let is_seen = |dot| covers.show(dot);
            let dots = (&self.model, place);
            self.sidebar.paint_beats(&mut canvas, dots, is_seen, &mut self.damage);
        }
        if repaint.has(Region::Status) {
            if let Some(version) = &self.model.refused {
                self.status.paint_refused(&mut canvas, status, version);
            } else if self.model.is_connected {
                let line = (&self.model.status, self.settings.status);
                let message = super::clipboard::status_message(
                    &self.panes,
                    (self.model.focused, self.pointer),
                    self.notice.as_deref(),
                );
                self.status.paint(&mut canvas, status, line, message);
            } else {
                // What the user is told now goes first, as over a live connection.
                let message = self.notice.as_deref().unwrap_or(strings::RECONNECTING);
                paint_warning(&mut canvas, status, message);
            }
            if pass_through.width > 0 {
                StatusBar::paint_pass_through(&mut canvas, pass_through, pointer);
            }
            self.damage.push(layout.status);
        }
    }

    /// Paints the window's border when it changed.
    fn paint_window_border(&mut self, target: &mut Target<'_>, repaint: Repaint) {
        let layout = self.layout;
        let chrome = self.theme.chrome;
        let frame = crate::layout::window_border(&self.spec);
        if repaint.has(Region::WindowBorder) && frame > 0 {
            // The window's 1 px border in the theme's border color (`docs/09` §1.1).
            crate::icons::outline(target, layout.window, frame, chrome.border);
            self.damage.extend(frame_edges(layout.window, frame));
        }
    }

    /// Which chrome regions look different from what the buffer of age `buffer_age` holds.
    fn regions_to_repaint(&mut self, generation: u64, buffer_age: u8) -> Repaint {
        let base = self.base_hash(generation);
        let looks = Region::ALL.map(|region| self.look(region, base));
        let mut repaint = Repaint([false; REGIONS]);
        for ((history, look), slot) in self.regions.iter_mut().zip(looks).zip(&mut repaint.0) {
            *slot = history.record(buffer_age, look);
        }
        repaint
    }

    /// What `region` looks like, as a hash over everything it shows.
    fn look(&self, region: Region, base: u64) -> u64 {
        match region {
            Region::Titlebar => {
                let project = self.model.shown_project().map(|p| p.name.as_str());
                hash_of((base, &self.titlebar, project, self.spec.state))
            }
            Region::Sidebar => {
                hash_of((base, &self.sidebar, &self.model.projects, self.model.focused))
            }
            Region::Beats => hash_of((base, self.sidebar.beat() == Beat::Small)),
            Region::NoPane => {
                let is_empty = self.panes.geometry.frames.is_empty();
                let card = (self.empty_card(), self.layers.empty);
                hash_of((base, is_empty, self.panes.background(), card))
            }
            Region::Status => {
                let model = &self.model;
                let message = super::clipboard::status_message(
                    &self.panes,
                    (self.model.focused, self.pointer),
                    self.notice.as_deref(),
                );
                let offers = (model.is_connected, &model.refused);
                let mode = (self.pass_through, self.pass_through_pointer());
                hash_of((base, &model.status, offers, message, mode))
            }
            Region::PaneBorder => {
                let geometry = &self.panes.geometry;
                let state = &self.pane_state;
                let state =
                    (state.refusal, state.hot_divider, state.ringing, self.panes.background());
                hash_of((base, &geometry.frames, &geometry.dividers, self.model.focused, state))
            }
            Region::WindowBorder => hash_of((base, self.spec.state)),
            Region::Ended => hash_of((base, &self.ended.cards, self.ended.state)),
            Region::Details => hash_of((base, self.ended_details())),
            Region::More => hash_of((base, self.more_button(), self.pane_state.is_on_more)),
            Region::SetAside => hash_of((base, &self.set_aside.card, self.set_aside.state)),
        }
    }

    /// What every chrome region's look depends on: layout, scale and glyph generation.
    fn base_hash(&self, generation: u64) -> u64 {
        hash_of((
            self.layout.window,
            self.spec.scale.get().to_bits(),
            generation,
            self.spec.sidebar,
        ))
    }
}

/// Paints the cards of ended sessions and the `details` of one, over all of them.
fn paint_ended(
    (ended, details): (&Ended, Option<(SessionId, Details)>),
    repaint: Repaint,
    canvas: &mut Canvas<'_, '_>,
    damage: &mut Vec<Rect>,
) {
    for card in ended.shown() {
        if repaint.has(Region::Ended) || is_touched(damage, card.rect()) {
            card.paint(canvas, &ended.state);
            damage.push(card.rect());
        }
    }
    if let Some((session, details)) = details
        && (repaint.has(Region::Details) || is_touched(damage, details.rect))
        && let Some(card) = ended.shown().find(|card| card.session() == session)
    {
        card.paint_details(canvas, details);
        damage.push(details.rect);
    }
}

/// Whether something was painted in `rect`: what lies over it is painted again.
fn is_touched(damage: &[Rect], rect: Rect) -> bool {
    damage.iter().any(|painted| !painted.intersect(&rect).is_empty())
}

/// The four edges of a `line`-thick outline of `rect`, as damage.
fn frame_edges(rect: Rect, line: u32) -> [Rect; 4] {
    [
        Rect { height: line, ..rect },
        Rect { y: rect.bottom().saturating_sub(line), height: line, ..rect },
        Rect { width: line, ..rect },
        Rect { x: rect.right().saturating_sub(line), width: line, ..rect },
    ]
}

fn hash_of(value: impl Hash) -> u64 {
    let mut hasher = DefaultHasher::new();
    value.hash(&mut hasher);
    hasher.finish()
}

/// Paints `text` in place of the status bar's items.
fn paint_warning(canvas: &mut Canvas<'_, '_>, strip: Rect, text: &str) {
    let chrome = canvas.theme.chrome;
    canvas.fill(strip, chrome.status_bg);
    let style = TextStyleSpec {
        size: TextSize::Small,
        weight: tokens::WEIGHT_LABEL,
        color: chrome.warning,
    };
    let x = strip.x.saturating_add(canvas.scale.px(tokens::SPACING * 3));
    canvas.text(text, x, strip, style);
}
