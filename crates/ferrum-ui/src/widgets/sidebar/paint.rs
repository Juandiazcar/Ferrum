//! Painting the sidebar: rows, the rename input in place of a name, the `…` button of the
//! hovered header and the drop line of a drag. Nothing here allocates (`docs/03` §3 rule 8: the
//! paint path), which `tests/alloc_sidebar.rs` checks.

use ferrum_config::Chrome;
use ferrum_render::{Rect, Rgb};

use crate::draw::{Canvas, TextSize, TextStyleSpec};
use crate::geometry::Scale;
use crate::icons::{self, Disclosure, Pen};
use crate::layout::SidebarMode;
use crate::model::{Model, SessionChips, SessionEntry, SessionState};
use crate::strings;
use crate::theme::blend;
use crate::tokens;
use crate::widgets::form::{self, Focus};

use super::{Beat, Place, Sidebar, SidebarRow, drag};

/// The rail shows a project's chip at this many times the status dot, so it reads as the
/// project's icon (`docs/09` §1: "icon rail").
const RAIL_CHIP_DOTS: u32 = 2;
/// Digits of the largest `usize`: the session count is formatted on the stack.
const COUNT_DIGITS: usize = 20;
/// The decimal base.
const DECIMAL: usize = 10;

/// `n` in decimal, written at the end of `buffer`.
fn decimal(n: usize, buffer: &mut [u8; COUNT_DIGITS]) -> &str {
    let mut start = COUNT_DIGITS;
    let mut rest = n;
    while let Some(slot) = start.checked_sub(1).and_then(|at| buffer.get_mut(at)) {
        // INVARIANT: `rest % DECIMAL` is below 10, so the cast keeps it.
        #[allow(clippy::cast_possible_truncation, reason = "a digit fits a u8")]
        let digit = (rest % DECIMAL) as u8;
        *slot = b'0'.saturating_add(digit);
        start -= 1;
        rest /= DECIMAL;
        if rest == 0 {
            break;
        }
    }
    buffer.get(start..).and_then(|digits| std::str::from_utf8(digits).ok()).unwrap_or_default()
}

impl Sidebar {
    /// Paints the sidebar at `place`.
    pub fn paint(
        &self,
        canvas: &mut Canvas<'_, '_>,
        place: Place,
        model: &Model,
        mode: SidebarMode,
    ) {
        let chrome = canvas.theme.chrome;
        let area = place.area;
        canvas.fill(area, chrome.chrome_bg);
        let hairline = canvas.scale.line(1);
        canvas.fill(
            Rect { x: area.right().saturating_sub(hairline), width: hairline, ..area },
            chrome.border,
        );
        let inner = within_line(canvas, place);
        for (row, rect) in self.rows(model, inner.area, inner.height) {
            canvas.fill(rect, self.background(canvas, model, (row, mode)));
            match mode {
                SidebarMode::Rail => paint_rail_row(canvas, rect, model, row),
                SidebarMode::Expanded(_) => self.paint_row(canvas, rect, model, row),
            }
            if self.focused == Some(row) {
                canvas.focus_ring(rect);
            }
        }
        self.paint_drop_line(canvas, model, inner);
    }

    /// Paints only the dots that beat and can be seen (`is_seen`), over what is behind them,
    /// adding them to `damage`.
    pub(crate) fn paint_beats(
        &self,
        canvas: &mut Canvas<'_, '_>,
        (model, place): (&Model, Place),
        is_seen: impl Fn(Rect) -> bool,
        damage: &mut Vec<Rect>,
    ) {
        let (metrics, place) = (canvas.metrics, within_line(canvas, place));
        for (row, rect, dot) in self.beating(model, place, (canvas.scale, &metrics)) {
            let SidebarRow::Session(project, session) = row else { continue };
            if !is_seen(dot) {
                continue;
            }
            let entry = model.projects.get(project).and_then(|p| p.sessions.get(session));
            let Some(entry) = entry else { continue };
            canvas.fill(dot, self.background(canvas, model, (row, SidebarMode::Expanded(0))));
            paint_dot(canvas, dot, entry, self.beat);
            if self.focused == Some(row) {
                canvas.focus_ring(rect); // the largest dot reaches it
            }
            damage.push(dot);
        }
    }

    /// What is behind `row`: pressed, under the pointer or the focused session's.
    fn background(
        &self,
        canvas: &Canvas<'_, '_>,
        model: &Model,
        (row, mode): (SidebarRow, SidebarMode),
    ) -> Rgb {
        let (chrome, metrics) = (canvas.theme.chrome, canvas.metrics);
        let is_focused = || match row {
            SidebarRow::Session(project, session) => {
                let entry = model.projects.get(project).and_then(|p| p.sessions.get(session));
                mode != SidebarMode::Rail && entry.is_some_and(|e| model.focused == Some(e.id))
            }
            _ => false,
        };
        if self.press.is_some_and(|p| p.row == row) || is_focused() {
            blend(chrome.accent, chrome.chrome_bg, metrics.selected_tint.get())
        } else if self.hovered == Some(row) && row != SidebarRow::Header {
            blend(chrome.text, chrome.chrome_bg, metrics.row_hover_tint.get())
        } else {
            chrome.chrome_bg
        }
    }

    fn paint_drop_line(&self, canvas: &mut Canvas<'_, '_>, model: &Model, place: Place) {
        let Some(drag) = self.drag else { return };
        let Some(drop) = drag::drop_at(self, model, place, drag) else { return };
        let line = canvas.scale.line(tokens::DROP_LINE);
        let y = drop.line_y().saturating_sub(line / 2).max(place.area.y);
        let rect = Rect { y, height: line, ..place.area };
        canvas.fill(rect, canvas.theme.chrome.accent);
    }

    fn paint_row(&self, canvas: &mut Canvas<'_, '_>, rect: Rect, model: &Model, row: SidebarRow) {
        let chrome = canvas.theme.chrome;
        let pad = canvas.scale.px(tokens::SPACING * 3);
        let text = |size, weight, color| TextStyleSpec { size, weight, color };
        match row {
            SidebarRow::Header => {
                let style = text(TextSize::Caption, tokens::WEIGHT_LABEL, chrome.muted);
                canvas.text(strings::PROJECTS, rect.x.saturating_add(pad), rect, style);
            }
            SidebarRow::Project(index) => self.paint_project(canvas, rect, model, index),
            SidebarRow::Session(project, session) => {
                self.paint_session(canvas, rect, model, (project, session));
            }
            SidebarRow::NewProject => {
                let style = text(TextSize::Body, tokens::WEIGHT_LABEL, chrome.muted);
                canvas.text(strings::NEW_PROJECT_BUTTON, rect.x.saturating_add(pad), rect, style);
            }
            SidebarRow::Settings => {
                let side = canvas.scale.px(tokens::SPACING * 3);
                let icon = Rect { x: rect.x.saturating_add(pad), width: side, ..rect };
                paint_settings_icon(canvas, icon);
                let x = icon.right().saturating_add(canvas.scale.px(tokens::SPACING));
                let style = text(TextSize::Body, tokens::WEIGHT_LABEL, chrome.muted);
                canvas.text(strings::SETTINGS, x, rect, style);
            }
        }
    }

    fn paint_project(&self, canvas: &mut Canvas<'_, '_>, rect: Rect, model: &Model, index: usize) {
        let Some(project) = model.projects.get(index) else { return };
        let (chrome, scale, metrics) = (canvas.theme.chrome, canvas.scale, canvas.metrics);
        let pad = scale.px(tokens::SPACING * 3);
        let state = if self.collapsed.contains(&project.id) {
            Disclosure::Collapsed
        } else {
            Disclosure::Expanded
        };
        let arrow_side = canvas.metric(metrics.disclosure_arrow.get());
        let arrow =
            Rect { x: rect.x.saturating_add(pad), width: scale.px(tokens::SPACING * 3), ..rect };
        icons::disclosure(canvas.target, arrow, state, chrome.muted, arrow_side);
        let dot = u32::from(metrics.dot_size.get());
        let chip_x = arrow.right().saturating_add(scale.px(tokens::SPACING));
        canvas.dot(Rect { x: chip_x, width: scale.px(dot), ..rect }, dot, project.color);
        let mut name_x =
            chip_x.saturating_add(scale.px(dot)).saturating_add(scale.px(tokens::SPACING * 2));
        let style = TextStyleSpec {
            size: TextSize::Body,
            weight: tokens::WEIGHT_PROJECT,
            color: chrome.text,
        };
        if let Some(icon) = &project.icon {
            let advance = canvas.text(icon, name_x, rect, style);
            name_x = name_x.saturating_add(advance).saturating_add(scale.px(tokens::SPACING));
        }
        let end = self.paint_count(canvas, rect, model, index);
        let name_area = Rect { x: name_x, width: end.saturating_sub(name_x), ..rect };
        if !self.paint_rename(canvas, name_area, super::RenameTarget::Project(project.id)) {
            canvas.text(&project.name, name_x, name_area, style);
        }
    }

    /// The session count, and the `…` button when the header is hovered; returns where they
    /// start.
    fn paint_count(
        &self,
        canvas: &mut Canvas<'_, '_>,
        rect: Rect,
        model: &Model,
        index: usize,
    ) -> u32 {
        let Some(project) = model.projects.get(index) else { return rect.right() };
        let chrome = canvas.theme.chrome;
        let pad = canvas.scale.px(tokens::SPACING * 3);
        let muted = TextStyleSpec {
            size: TextSize::Small,
            weight: tokens::WEIGHT_BODY,
            color: chrome.muted,
        };
        let mut end = rect.right().saturating_sub(pad);
        if self.hovered == Some(SidebarRow::Project(index)) {
            end = paint_more(canvas, rect);
        }
        let mut buffer = [0; COUNT_DIGITS];
        let count = decimal(project.sessions.len(), &mut buffer);
        let width = canvas.text.width(count, TextSize::Small);
        let x = end.saturating_sub(width);
        canvas.text(count, x, rect, muted);
        x.saturating_sub(canvas.scale.px(tokens::SPACING))
    }

    /// Paints the rename input when `target` is being renamed; `true` then.
    fn paint_rename(
        &self,
        canvas: &mut Canvas<'_, '_>,
        area: Rect,
        target: super::RenameTarget,
    ) -> bool {
        match self.renaming() {
            Some((renamed, input)) if renamed == target => {
                form::input(canvas, area, input, Focus::Focused);
                true
            }
            _ => false,
        }
    }

    fn paint_session(
        &self,
        canvas: &mut Canvas<'_, '_>,
        rect: Rect,
        model: &Model,
        at: (usize, usize),
    ) {
        let Some(entry) = model.projects.get(at.0).and_then(|p| p.sessions.get(at.1)) else {
            return;
        };
        let (chrome, scale) = (canvas.theme.chrome, canvas.scale);
        let dot = dot_rect((scale, &canvas.metrics), rect);
        let is_cut = dot.bottom() > rect.bottom();
        paint_dot(canvas, dot, entry, if is_cut { Beat::Full } else { self.beat });
        let x = dot.right().saturating_add(scale.px(tokens::SPACING * 2));
        let pad = scale.px(tokens::SPACING * 3);
        let end = if self.hovered == Some(SidebarRow::Session(at.0, at.1)) {
            paint_more(canvas, rect)
        } else {
            rect.right().saturating_sub(pad)
        };
        let area = Rect { width: end.saturating_sub(x), x, ..rect };
        if !self.paint_rename(canvas, area, super::RenameTarget::Session(entry.id)) {
            let style = TextStyleSpec {
                size: TextSize::Body,
                weight: tokens::WEIGHT_SESSION,
                color: chrome.text,
            };
            let advance = canvas.text(&entry.name, x, area, style);
            paint_chips(canvas, area, x.saturating_add(advance), &entry.chips);
        }
    }
}

/// The `…` button at the right end of a hovered row; returns where it starts.
fn paint_more(canvas: &mut Canvas<'_, '_>, rect: Rect) -> u32 {
    let width = canvas.text.width(strings::MORE, TextSize::Small);
    let more = rect.right().saturating_sub(rect.height);
    let x = more.saturating_add(rect.height.saturating_sub(width) / 2);
    let (size, weight) = (TextSize::Small, tokens::WEIGHT_BODY);
    let color = canvas.theme.chrome.text;
    canvas.text(strings::MORE, x, rect, TextStyleSpec { size, weight, color });
    more
}

/// `place` without the line at the sidebar's edge: where the rows are painted.
fn within_line(canvas: &Canvas<'_, '_>, place: Place) -> Place {
    let width = place.area.width.saturating_sub(canvas.scale.line(1));
    Place { area: Rect { width, ..place.area }, ..place }
}

/// The square of the dot of a session item in its row `rect`.
pub(super) fn dot_rect((scale, metrics): (Scale, &Chrome), rect: Rect) -> Rect {
    let side = scale.px(u32::from(metrics.dot_size.get())).max(1);
    let x = rect.x.saturating_add(scale.px(u32::from(metrics.item_indent.get())));
    let y = rect.y.saturating_add(rect.height.saturating_sub(side) / 2);
    Rect::new(x, y, side, side)
}

/// The dot of the session `entry` in its square `dot`, at the step `beat` when it beats.
fn paint_dot(canvas: &mut Canvas<'_, '_>, dot: Rect, entry: &SessionEntry, beat: Beat) {
    let chrome = canvas.theme.chrome;
    let diameter = u32::from(canvas.metrics.dot_size.get());
    let color = match entry.state {
        SessionState::Running if entry.chips.is_busy => chrome.accent,
        SessionState::Running => chrome.muted,
        SessionState::Activity => chrome.success,
        SessionState::Bell => chrome.warning,
        SessionState::Exited | SessionState::Killed => chrome.border,
        SessionState::Failed => chrome.danger,
    };
    let is_small = entry.is_beating() && beat == Beat::Small;
    canvas.dot(dot, if is_small { diameter / 2 } else { diameter }, color);
}

fn paint_rail_row(canvas: &mut Canvas<'_, '_>, rect: Rect, model: &Model, row: SidebarRow) {
    let chrome = canvas.theme.chrome;
    let dot = u32::from(canvas.metrics.dot_size.get());
    match row {
        SidebarRow::Project(index) => {
            if let Some(project) = model.projects.get(index) {
                canvas.dot(rect, dot.saturating_mul(RAIL_CHIP_DOTS), project.color);
            }
        }
        SidebarRow::Session(project, session) => {
            let Some(entry) = model.projects.get(project).and_then(|p| p.sessions.get(session))
            else {
                return;
            };
            let color = if model.focused == Some(entry.id) { chrome.accent } else { chrome.muted };
            canvas.dot(rect, dot, color);
        }
        SidebarRow::NewProject => {
            let style = TextStyleSpec {
                size: TextSize::Title,
                weight: tokens::WEIGHT_LABEL,
                color: chrome.muted,
            };
            let width = canvas.text.width(strings::NEW_PROJECT_RAIL, TextSize::Title);
            let x = rect.x.saturating_add(rect.width.saturating_sub(width) / 2);
            canvas.text(strings::NEW_PROJECT_RAIL, x, rect, style);
        }
        SidebarRow::Settings => paint_settings_icon(canvas, rect),
        SidebarRow::Header => {}
    }
}

fn paint_settings_icon(canvas: &mut Canvas<'_, '_>, around: Rect) {
    let side = canvas.scale.px(tokens::SPACING * 3);
    let pen = Pen { side, line: canvas.scale.line(1) };
    icons::settings(canvas.target, around, canvas.theme.chrome.muted, pen);
}

/// The chips after a session's name (from `x`, inside `area`): branch, command hint, progress, exit code,
/// in the small size; a failing exit code in the danger color.
fn paint_chips(canvas: &mut Canvas<'_, '_>, area: Rect, x: u32, chips: &SessionChips) {
    let chrome = canvas.theme.chrome;
    let gap = canvas.scale.px(tokens::SPACING * 2);
    let mut x = x;
    if let Some(branch) = &chips.branch {
        x = chip(canvas, (area, x.saturating_add(gap)), branch, chrome.muted);
    }
    if let Some(hint) = &chips.hint {
        x = chip(canvas, (area, x.saturating_add(gap)), hint, chrome.tertiary);
    }
    if let Some(percent) = chips.progress {
        let mut digits = [0; COUNT_DIGITS];
        let number = decimal(usize::from(percent), &mut digits);
        x = chip(canvas, (area, x.saturating_add(gap)), number, chrome.accent);
        x = chip(canvas, (area, x), strings::PERCENT, chrome.accent);
    }
    if let Some(code) = chips.exit_code {
        let color = if code == 0 { chrome.muted } else { chrome.danger };
        x = chip(canvas, (area, x.saturating_add(gap)), strings::EXIT_CHIP, color);
        if code < 0 {
            x = chip(canvas, (area, x), "-", color);
        }
        let mut digits = [0; COUNT_DIGITS];
        let magnitude = usize::try_from(code.unsigned_abs()).unwrap_or(usize::MAX);
        let _end = chip(canvas, (area, x), decimal(magnitude, &mut digits), color);
    }
}

/// Paints `text` small at `x` (cut at the end of `area`); returns where it ends.
fn chip(canvas: &mut Canvas<'_, '_>, (area, x): (Rect, u32), text: &str, color: Rgb) -> u32 {
    if x >= area.right() {
        return x;
    }
    let style = TextStyleSpec { size: TextSize::Small, weight: tokens::WEIGHT_BODY, color };
    let room = Rect { x, width: area.right().saturating_sub(x), ..area };
    x.saturating_add(canvas.text(text, x, room, style))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn counts_are_written_on_the_stack() {
        let mut buffer = [0; COUNT_DIGITS];
        assert_eq!(decimal(0, &mut buffer), "0");
        assert_eq!(decimal(42, &mut buffer), "42");
        assert_eq!(decimal(usize::MAX, &mut buffer), usize::MAX.to_string());
    }
}
