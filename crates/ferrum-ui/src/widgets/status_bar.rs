//! The status strip (`FR-UI-005`, `docs/09` §1): left to right the project name, git branch,
//! focused session's cwd and session count; a spacer; the extension slots (`docs/02` §9:
//! [`StatusItem`] trait objects, empty in v1.0, for Phase 2 meters); then Ferrum's own live
//! memory with the brand's memory ruler (`docs/spec/docs/design/brand.md`: 50 ticks, one per MB
//! of the budget, filled rust up to the current use). Each built-in item can be hidden
//! (`window.status_bar` settings).

use std::fmt::Write as _;

use ferrum_config::StatusBar as StatusSettings;
use ferrum_render::Rect;

use crate::draw::{Canvas, TextSize, TextStyleSpec};
use crate::geometry::{center_y, split_right};
use crate::model::StatusLine;
use crate::strings;
use crate::tokens;
use crate::widgets::form::{self, ButtonLook, Look, Pointer};

/// Bytes in a megabyte (`docs/03` budgets are in MB, 10^6 bytes).
const MEGABYTE: u64 = 1_000_000;
/// The powerline branch symbol (U+E0A0), in the embedded font's subset.
const BRANCH_SYMBOL: &str = "\u{e0a0}";

/// An extension item of the status strip (`docs/02` §9).
pub trait StatusItem: std::fmt::Debug {
    /// Writes the item's text; nothing hides it.
    fn write(&self, out: &mut String);
}

/// The status strip.
#[derive(Debug, Default)]
pub struct StatusBar {
    items: Vec<Box<dyn StatusItem>>,
    text: String,
}

impl StatusBar {
    /// Adds an extension item, shown before the memory item.
    pub fn add_item(&mut self, item: Box<dyn StatusItem>) {
        self.items.push(item);
    }

    /// Paints the strip into `strip`; `message` (a hovered link's target or a notice,
    /// `docs/10` §3 item 6) takes the place of the left items while there is one.
    pub fn paint(
        &mut self,
        canvas: &mut Canvas<'_, '_>,
        strip: Rect,
        (line, shown): (&StatusLine, StatusSettings),
        message: Option<&str>,
    ) {
        let chrome = canvas.theme.chrome;
        let scale = canvas.scale;
        canvas.fill(strip, chrome.status_bg);
        let hairline = scale.line(1);
        canvas.fill(Rect { height: hairline, ..strip }, chrome.border);
        let mut right = strip.right().saturating_sub(scale.px(tokens::SPACING * 3));
        if shown.memory
            && let Some(bytes) = line.memory_bytes
        {
            right = self.paint_memory(canvas, strip, right, bytes);
        }
        right = self.paint_items(canvas, strip, right);
        let left_area = Rect { width: right.saturating_sub(strip.x), ..strip };
        match message {
            Some(message) => {
                let x = left_area.x.saturating_add(canvas.scale.px(tokens::SPACING * 3));
                canvas.text(message, x, left_area, plain_style(canvas));
            }
            None => self.paint_left(canvas, left_area, (line, shown)),
        }
    }

    /// Paints the extension items right-aligned at `right`; returns the new right edge.
    fn paint_items(&mut self, canvas: &mut Canvas<'_, '_>, strip: Rect, mut right: u32) -> u32 {
        let gap = canvas.scale.px(tokens::SPACING * 4);
        let style = plain_style(canvas);
        for item in &self.items {
            self.text.clear();
            item.write(&mut self.text);
            let width = canvas.text.width(&self.text, TextSize::Small);
            right = right.saturating_sub(width);
            canvas.text(&self.text, right, strip, style);
            right = right.saturating_sub(gap);
        }
        right
    }

    /// Paints the project, branch, cwd and session count from the left of `area`.
    fn paint_left(
        &mut self,
        canvas: &mut Canvas<'_, '_>,
        area: Rect,
        (line, shown): (&StatusLine, StatusSettings),
    ) {
        let gap = canvas.scale.px(tokens::SPACING * 4);
        let plain = plain_style(canvas);
        let strong = TextStyleSpec { weight: tokens::WEIGHT_LABEL, ..plain };
        let mut x = area.x.saturating_add(canvas.scale.px(tokens::SPACING * 3));
        if shown.project && !line.project.is_empty() {
            x = x.saturating_add(canvas.text(&line.project, x, area, strong)).saturating_add(gap);
        }
        if shown.branch
            && let Some(branch) = &line.branch
        {
            self.text.clear();
            // Writing to a String never fails.
            let _ = write!(self.text, "{BRANCH_SYMBOL} {branch}");
            x = x.saturating_add(canvas.text(&self.text, x, area, plain)).saturating_add(gap);
        }
        if shown.cwd
            && let Some(cwd) = &line.cwd
        {
            x = x.saturating_add(canvas.text(cwd, x, area, plain)).saturating_add(gap);
        }
        if shown.session_count {
            let template = if line.session_count == 1 {
                strings::SESSIONS_ONE
            } else {
                strings::SESSIONS_MANY
            };
            strings::fill(template, line.session_count, &mut self.text);
            canvas.text(&self.text, x, area, plain);
        }
    }

    /// Paints the item of the pass-through mode (`docs/09` §7), a button that fills `rect`.
    pub fn paint_pass_through(canvas: &mut Canvas<'_, '_>, rect: Rect, pointer: Pointer) {
        let look = Look { base: ButtonLook::Primary, pointer };
        let (fill, color, weight) =
            form::button_colors(&canvas.theme.chrome, &canvas.metrics, look);
        canvas.fill(rect, fill);
        let x = rect.x.saturating_add(canvas.scale.px(tokens::SPACING * 3));
        let style = TextStyleSpec { size: TextSize::Small, weight, color };
        canvas.text(strings::PASS_THROUGH_ON, x, rect, style);
    }

    /// Paints the refusal of a daemon of another protocol `version`, with the offer to restart
    /// it (`docs/02` §4, `docs/09` §12).
    pub fn paint_refused(&mut self, canvas: &mut Canvas<'_, '_>, strip: Rect, version: &str) {
        let chrome = canvas.theme.chrome;
        canvas.fill(strip, chrome.status_bg);
        let style = TextStyleSpec {
            size: TextSize::Small,
            weight: tokens::WEIGHT_LABEL,
            color: chrome.danger,
        };
        strings::fill(strings::DAEMON_REFUSED, version, &mut self.text);
        let x = strip.x.saturating_add(canvas.scale.px(tokens::SPACING * 3));
        canvas.text(&self.text, x, strip, style);
    }

    /// Paints "ferrum N MB" and the ruler, right-aligned at `right`; returns the new right edge.
    fn paint_memory(
        &mut self,
        canvas: &mut Canvas<'_, '_>,
        strip: Rect,
        right: u32,
        bytes: u64,
    ) -> u32 {
        let chrome = canvas.theme.chrome;
        let scale = canvas.scale;
        let tick = scale.line(u32::from(canvas.metrics.ruler_tick.get()));
        let ruler_width = tick.saturating_mul(2).saturating_mul(tokens::RULER_TICKS);
        let (ruler, _) =
            split_right(Rect { width: right.saturating_sub(strip.x), ..strip }, ruler_width);
        // The ticks are half the bar's height (`docs/spec/docs/design/brand.md` ruler).
        let ruler = center_y(ruler, strip.height / 2);
        let used = bytes.div_ceil(MEGABYTE);
        for index in 0..tokens::RULER_TICKS {
            let x = ruler.x.saturating_add(index.saturating_mul(2).saturating_mul(tick));
            let color = if u64::from(index) < used { chrome.accent } else { chrome.border };
            canvas.fill(Rect { x, width: tick, ..ruler }, color);
        }
        strings::fill(strings::MEMORY, bytes / MEGABYTE, &mut self.text);
        let width = canvas.text.width(&self.text, TextSize::Small);
        let x = ruler.x.saturating_sub(scale.px(tokens::SPACING * 2)).saturating_sub(width);
        let style = TextStyleSpec {
            size: TextSize::Small,
            weight: tokens::WEIGHT_LABEL,
            color: chrome.status_fg,
        };
        canvas.text(&self.text, x, strip, style);
        x.saturating_sub(scale.px(tokens::SPACING * 4))
    }
}

/// The status text style: small, body weight, the status color.
fn plain_style(canvas: &Canvas<'_, '_>) -> TextStyleSpec {
    TextStyleSpec {
        size: TextSize::Small,
        weight: tokens::WEIGHT_BODY,
        color: canvas.theme.chrome.status_fg,
    }
}
