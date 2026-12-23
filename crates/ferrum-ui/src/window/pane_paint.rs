//! Painting the terminal area (`docs/09` §1, §4): each pane's rows, the panes' borders (the
//! focused one's accent, shaken or in the danger color after a refused split, the warning color
//! while a bell pulses), the 1 px
//! dividers, and the drop zone of a session dragged over a pane.
//!
//! A border is drawn in the band between a pane's frame and its grid: the border itself plus,
//! for the shake, at most the horizontal padding. The band is cleared before the border is drawn,
//! so the shake never covers or erases the pane's text.

use ferrum_render::{Glyphs, Rect, Target};

use super::WindowView;
use super::pane_events::SHAKE_STEPS;
use super::pane_state::Refusal;
use crate::action::Direction;
use crate::panes::Placement;
use crate::tokens;

/// How a pane's border is drawn this frame.
#[derive(Debug, Clone, Copy)]
struct BorderLook {
    /// The border's width.
    line: u32,
    /// How far the shake may move it into the padding.
    reach: u32,
}

impl WindowView {
    /// Paints the shown panes, or the empty terminal area when there is none.
    pub(super) fn paint_panes(&mut self, glyphs: &mut Glyphs, target: &mut Target<'_>, age: u8) {
        if self.panes.geometry.frames.is_empty() {
            let area = self.layout.terminal;
            target.fill(area, self.theme.terminal.background);
            self.damage.push(area);
            return;
        }
        self.panes.paint(glyphs, target, age, &mut self.damage);
        self.paint_drop_zone(target);
    }

    /// Paints every pane's border (the accent on the focused one, `docs/09` §1: "One pane has
    /// focus (accent border, 1–2 px)") and the dividers in the theme's border color, the one
    /// hovered or dragged in the accent.
    pub(super) fn paint_pane_borders(&mut self, target: &mut Target<'_>) {
        let look = self.border_look();
        let chrome = self.theme.chrome;
        let background = self.theme.terminal.background;
        for frame in &self.panes.geometry.frames {
            clear_band(target, frame.rect, look, background);
            let focused = self.model.focused == Some(frame.session);
            let (rect, color) = match self.pane_state.refusal {
                _ if self.pane_state.ringing == Some(frame.session) => (frame.rect, chrome.warning),
                _ if !focused => (frame.rect, background),
                // No padding to move into: the border shows the refusal in the danger color for
                // the shake's steps instead, so a refused split is never silent (`docs/09` §4).
                Some(Refusal::Shaking(_)) if look.reach == 0 => (frame.rect, chrome.danger),
                Some(Refusal::Shaking(step)) => {
                    (wobble(frame.rect, step, look.reach), chrome.accent)
                }
                Some(Refusal::Marked) => (frame.rect, chrome.danger),
                None => (frame.rect, chrome.accent),
            };
            crate::icons::outline(target, rect, look.line, color);
            self.damage.push(frame.rect);
        }
        for (index, divider) in self.panes.geometry.dividers.iter().enumerate() {
            let hot = self.pane_state.hot_divider == Some(index);
            target.fill(divider.line, if hot { chrome.accent } else { chrome.border });
            self.damage.push(divider.line);
        }
    }

    /// The border's width and how far the shake may move it: `appearance.chrome.shake_offset`,
    /// never past the horizontal padding (the grid starts there).
    fn border_look(&self) -> BorderLook {
        let line = self.spec.scale.line(u32::from(self.settings.chrome.focus_border.get()));
        let shake = self.spec.scale.px(u32::from(self.settings.chrome.shake_offset.get()));
        let padding = self.pane_state.laid_out.map_or(0, |(_, cell)| cell.padding.0);
        BorderLook { line, reach: shake.min(padding) }
    }

    /// The half (or the whole) of the pane a dragged session would land on, outlined with the
    /// 2 px accent drop line (`docs/09` §2).
    fn paint_drop_zone(&mut self, target: &mut Target<'_>) {
        let Some((_, pane, placement)) = self.pane_state.drop else { return };
        let Some(frame) = self.panes.geometry.frame_of(pane) else { return };
        let zone = zone_rect(frame.rect, placement);
        let line = self.spec.scale.line(tokens::DROP_LINE);
        crate::icons::outline(target, zone, line, self.theme.chrome.accent);
        self.damage.push(zone);
    }
}

/// Fills the band of `frame` a border may be drawn in: the border on every side, plus the
/// shake's reach on the left and right (padding, never the grid).
fn clear_band(target: &mut Target<'_>, frame: Rect, look: BorderLook, color: ferrum_render::Rgb) {
    let side = look.line.saturating_add(look.reach).min(frame.width);
    let edge = look.line.min(frame.height);
    let right = frame.right().saturating_sub(side);
    let bottom = frame.bottom().saturating_sub(edge);
    target.fill(Rect { width: side, ..frame }, color);
    target.fill(Rect { x: right, width: side, ..frame }, color);
    target.fill(Rect { height: edge, ..frame }, color);
    target.fill(Rect { y: bottom, height: edge, ..frame }, color);
}

/// The border's rectangle at shake step `step`: its left edge moved in by `reach`, then its
/// right edge, then at rest (it stays inside the frame, within the padding).
fn wobble(frame: Rect, step: u8, reach: u32) -> Rect {
    let width = frame.width.saturating_sub(reach);
    match step {
        0 => Rect { x: frame.x.saturating_add(reach), width, ..frame },
        step if step.saturating_add(1) < SHAKE_STEPS => Rect { width, ..frame },
        _ => frame,
    }
}

/// The part of `pane` a placement fills: a half for a split, all of it for a swap.
pub(super) fn zone_rect(pane: Rect, placement: Placement) -> Rect {
    let (half_w, half_h) = (pane.width / 2, pane.height / 2);
    let rest_w = pane.width.saturating_sub(half_w);
    let rest_h = pane.height.saturating_sub(half_h);
    match placement {
        Placement::Swap => pane,
        Placement::Beside(Direction::Left) => Rect { width: half_w, ..pane },
        Placement::Beside(Direction::Right) => {
            Rect { x: pane.x.saturating_add(half_w), width: rest_w, ..pane }
        }
        Placement::Beside(Direction::Up) => Rect { height: half_h, ..pane },
        Placement::Beside(Direction::Down) => {
            Rect { y: pane.y.saturating_add(half_h), height: rest_h, ..pane }
        }
    }
}
