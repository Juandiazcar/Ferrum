//! The pane's scrollbar and its *Scroll to bottom* chip (`docs/09` §5: "thin overlay, appears on
//! scroll/hover; shows search hits and prompt marks"; a chip "when scrolled up and new output
//! arrives"). The bar lies on the pane's right edge, inside the padding, while the view scrolls
//! and `appearance.chrome.scrollbar_linger_ms` after, while the pointer is on it and while a
//! search shows its matches. The alternate screen has no history, so no bar.

use std::hash::{Hash, Hasher};

use ferrum_proto::Modes;
use ferrum_render::{Grid, Rect};

use super::TerminalView;
use super::find::MATCH_COLOR;
use crate::action::Action;
use crate::draw::{Canvas, TextSize, UiText};
use crate::geometry::{Point, Scale};
use crate::strings;
use crate::tokens;
use crate::widgets::form::{self, ButtonLook, Look, Pointer};

/// Shortest thumb in logical pixels: with a long history its true size would be a line too thin to
/// grab (24 px, the height of the chrome's buttons).
const MIN_THUMB: u32 = 24;
/// Height of a mark in logical pixels: two, so it shows beside the hairlines of the chrome.
const MARK_LINE: u32 = 2;

/// The scrollbar's state.
#[derive(Debug, Default)]
pub(super) struct Scrollbar {
    /// The oldest line of the session, with its numbering, when the daemon last told it.
    first_line: Option<(u32, u64)>,
    /// The prompts' lines, oldest first, in the numbering of `first_line`.
    prompts: Vec<u64>,
    /// The view scrolled since the window last looked.
    pub(super) has_scrolled: bool,
    /// The view scrolled lately.
    lingers: bool,
    /// The pointer is on the bar, or drags it.
    pointer: Pointer,
    marks: Marks,
    pub(super) chip: Chip,
}

/// What is known of the prompt marks, as of the window's last look.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
enum Marks {
    /// The bar is not wanted: nobody asks.
    #[default]
    Unwanted,
    /// They are to be asked for.
    Stale,
    /// They were asked for, and nothing changed since.
    Asked,
}

/// The *Scroll to bottom* chip.
#[derive(Debug, Default)]
pub(super) struct Chip {
    /// Output came while the view was scrolled back.
    pub(super) has_unseen: bool,
    /// Where it is, when it is shown.
    rect: Option<Rect>,
    pointer: Pointer,
}

impl Scrollbar {
    /// A new screen: its lines may be numbered in another way.
    pub(super) fn forget(&mut self) {
        self.first_line = None;
        self.prompts.clear();
        self.has_scrolled = false;
        self.chip.has_unseen = false;
    }

    /// The daemon told the oldest line (`HistoryWindow`).
    pub(super) fn set_first_line(&mut self, numbering: u32, line: u64) {
        if self.first_line.is_some_and(|(before, _)| before != numbering) {
            self.prompts.clear();
        }
        self.first_line = Some((numbering, line));
    }

    pub(super) fn set_prompts(&mut self, first_line: (u32, u64), prompts: &[u64]) {
        self.first_line = Some(first_line);
        self.prompts.clear();
        self.prompts.extend_from_slice(prompts);
    }
}

/// The bar's place and what it stands for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Track {
    rect: Rect,
    thumb: Rect,
    /// The oldest line, the live screen's first one, and how many lines there are in all.
    first: u64,
    top: u64,
    total: u64,
}

impl Track {
    /// Where `line` is on the bar.
    fn y_of(&self, line: u64) -> u32 {
        let past = line.saturating_sub(self.first).min(self.total);
        self.rect.y.saturating_add(scaled(past, self.rect.height, self.total))
    }

    /// How far the thumb can move.
    fn travel(&self) -> u32 {
        self.rect.height.saturating_sub(self.thumb.height)
    }
}

/// `value` of `whole`, on a length of `length` pixels.
fn scaled(value: u64, length: u32, whole: u64) -> u32 {
    let pixels = u128::from(value) * u128::from(length) / u128::from(whole.max(1));
    u32::try_from(pixels).unwrap_or(length).min(length)
}

impl TerminalView {
    /// Whether the bar should be shown, when there is history.
    fn is_bar_wanted(&self) -> bool {
        let Scrollbar { lingers, pointer, .. } = &self.scrollbar;
        *lingers || *pointer != Pointer::Away || self.has_answer()
    }

    /// The bar over the history, shown or not; `None` with no history to scroll.
    fn track(&self, scale: Scale) -> Option<Track> {
        let cache = self.cache.as_ref()?;
        let (_, top) = self.select.top?;
        let first = self.first_line()?;
        if first >= top || cache.modes().modes.contains(Modes::ALT_SCREEN) {
            return None;
        }
        let rows = u64::from(cache.size().rows);
        let total = (top - first).saturating_add(rows);
        let rect = self.strip(scale);
        let height = scaled(rows, rect.height, total).max(scale.px(MIN_THUMB)).min(rect.height);
        let above = top.saturating_sub(u64::from(cache.offset())).saturating_sub(first);
        let y = scaled(above, rect.height - height, top - first);
        let thumb = Rect { y: rect.y.saturating_add(y), height, ..rect };
        Some(Track { rect, thumb, first, top, total })
    }

    /// The pane's right edge, where the bar is.
    fn strip(&self, scale: Scale) -> Rect {
        let width = scale.px(u32::from(self.chrome.scrollbar_width.get())).min(self.pane.width);
        Rect { x: self.pane.right().saturating_sub(width), width, ..self.pane }
    }

    /// Whether lines may have scrolled off the screen: until the daemon tells the oldest one, any
    /// line above the screen counts.
    fn may_have_history(&self) -> bool {
        let is_alternate =
            self.cache.as_ref().is_none_or(|c| c.modes().modes.contains(Modes::ALT_SCREEN));
        let first = self.first_line().unwrap_or(0);
        !is_alternate && self.select.top.is_some_and(|(_, top)| top > first)
    }

    /// The window looks after an event: whether the view scrolled since it last did.
    pub(crate) fn take_scrolled(&mut self) -> bool {
        let scrolled = std::mem::take(&mut self.scrollbar.has_scrolled);
        self.scrollbar.lingers |= scrolled;
        scrolled
    }

    /// The text changed: while the bar is wanted, its marks are to be asked for again.
    pub(crate) fn marks_changed(&mut self) {
        if self.scrollbar.marks == Marks::Asked {
            self.scrollbar.marks = Marks::Stale;
        }
    }

    /// Whether the prompt marks are to be asked for: the bar is wanted, and it just appeared, the
    /// text changed, or a new screen came.
    pub(crate) fn needs_marks(&mut self) -> bool {
        self.scrollbar.marks = match self.scrollbar.marks {
            _ if !self.is_bar_wanted() => Marks::Unwanted,
            Marks::Asked if self.first_line().is_some() || self.is_asking() => Marks::Asked,
            _ => Marks::Stale,
        };
        self.scrollbar.marks == Marks::Stale
    }

    /// The marks needed were asked for.
    pub(super) fn marks_asked(&mut self) {
        if self.scrollbar.marks == Marks::Stale {
            self.scrollbar.marks = Marks::Asked;
        }
    }

    /// The oldest line, when it is known in the numbering of the screen.
    fn first_line(&self) -> Option<u64> {
        let (numbering, _) = self.select.top?;
        let (known, first) = self.scrollbar.first_line?;
        (known == numbering).then_some(first)
    }

    /// The bar's time after a scroll is over; `true` when it was shown for it.
    pub(crate) fn end_linger(&mut self) -> bool {
        std::mem::take(&mut self.scrollbar.lingers)
    }

    /// Lays the chip out at the bottom of the pane while the view is scrolled back and output
    /// came; a pane it does not fit in has none (its shortcut stays).
    pub(crate) fn lay_out_chip(&mut self, scale: Scale, text: &UiText) {
        if self.offset() == 0 {
            self.scrollbar.chip.has_unseen = false;
        }
        let step = scale.px(tokens::SPACING);
        let width = text
            .width(strings::SCROLL_TO_BOTTOM, TextSize::Body)
            .saturating_add(step.saturating_mul(6));
        let height = scale.px(u32::from(self.chrome.button_height.get()));
        let above = height.saturating_add(step.saturating_mul(2));
        let fits = width <= self.pane.width && above <= self.pane.height;
        self.scrollbar.chip.rect = (self.scrollbar.chip.has_unseen && fits).then(|| Rect {
            x: self.pane.x.saturating_add((self.pane.width - width) / 2),
            y: self.pane.bottom().saturating_sub(above),
            width,
            height,
        });
        if self.scrollbar.chip.rect.is_none() {
            self.scrollbar.chip.pointer = Pointer::Away;
        }
    }

    /// The pointer is at `point`, or elsewhere: `true` when the bar or the chip looks different.
    pub(crate) fn hover_scrollbar(&mut self, point: Option<Point>, scale: Scale) -> bool {
        let on_bar = point.is_some_and(|point| self.is_on_bar(point, scale));
        let on_chip = point.zip(self.scrollbar.chip.rect).is_some_and(|(at, chip)| at.is_in(chip));
        let pointer = |is_over| if is_over { Pointer::Over } else { Pointer::Away };
        let now = (pointer(on_bar), pointer(on_chip));
        let before = (self.scrollbar.pointer, self.scrollbar.chip.pointer);
        (self.scrollbar.pointer, self.scrollbar.chip.pointer) = now;
        now != before
    }

    /// Whether the bar or the chip has the pointer.
    pub(crate) fn has_pointer_over(&self) -> bool {
        self.scrollbar.pointer != Pointer::Away || self.scrollbar.chip.pointer != Pointer::Away
    }

    /// Whether `point` is on the bar's side of the text: the padding right of the grid, and the
    /// bar itself. The pointer there brings the bar, so it need not be known yet.
    fn is_on_bar(&self, point: Point, scale: Scale) -> bool {
        let Some(grid) = self.grid().filter(|_| self.may_have_history()) else { return false };
        let strip = self.strip(scale);
        let x = strip.x.min(text_end(&grid));
        point.is_in(Rect { x, width: strip.right().saturating_sub(x), ..strip })
    }

    /// A left press at `point`: on the chip it scrolls to the bottom; on the bar it starts a drag,
    /// from where the thumb was grabbed, or from its middle after moving it under the pointer.
    pub(crate) fn press_scrollbar(
        &mut self,
        point: Point,
        scale: Scale,
        out: &mut Vec<Action>,
    ) -> Option<Grab> {
        if self.scrollbar.chip.rect.is_some_and(|chip| point.is_in(chip)) {
            self.scrollbar.chip.pointer = Pointer::Down;
            self.back_to_live(out);
            return Some(Grab::Chip);
        }
        if !self.is_on_bar(point, scale) {
            return None;
        }
        let thumb = self.track(scale)?.thumb;
        self.scrollbar.pointer = Pointer::Down;
        let is_on_thumb = (thumb.y..thumb.bottom()).contains(&point.y);
        let grab = if is_on_thumb { point.y - thumb.y } else { thumb.height / 2 };
        self.drag_scrollbar(point.y, grab, scale, out);
        Some(Grab::Thumb(grab))
    }

    /// The thumb, held `grab` pixels under its top, is dragged to `y`.
    pub(crate) fn drag_scrollbar(
        &mut self,
        y: u32,
        grab: u32,
        scale: Scale,
        out: &mut Vec<Action>,
    ) {
        let Some(track) = self.track(scale) else { return };
        let history = track.top - track.first;
        let above = y.saturating_sub(grab).saturating_sub(track.rect.y).min(track.travel());
        let travel = u64::from(track.travel().max(1));
        // Rounded to the nearest line, so a press that does not move the thumb does not scroll.
        let lines = u64::from(above).saturating_mul(history).saturating_add(travel / 2) / travel;
        if self.track(scale).is_some_and(|now| now.thumb.y == track.rect.y + above) {
            return;
        }
        self.show_line(track.first.saturating_add(lines), 0, out);
    }

    /// Whether the chip, or a bar wider than the padding, lies over the text.
    pub(crate) fn is_text_covered(&self, scale: Scale) -> bool {
        let is_over =
            |track: &Track| self.grid().is_some_and(|grid| track.rect.x < text_end(&grid));
        let track = self.track(scale).filter(|_| self.is_bar_wanted());
        self.scrollbar.chip.rect.is_some() || track.as_ref().is_some_and(is_over)
    }

    /// Adds where the bar and the chip are to `look`: where they were is repainted.
    pub(crate) fn hash_over(&self, scale: Scale, look: &mut impl Hasher) {
        let track = self.track(scale).filter(|_| self.is_bar_wanted());
        for rect in track.map(|track| track.rect).into_iter().chain(self.scrollbar.chip.rect) {
            rect.hash(look);
        }
    }

    /// Paints the bar and the chip over the pane, adding them to `damage`.
    pub(crate) fn paint_over(&self, canvas: &mut Canvas<'_, '_>, damage: &mut Vec<Rect>) {
        if let Some(track) = self.track(canvas.scale).filter(|_| self.is_bar_wanted()) {
            self.paint_track(canvas, &track);
            damage.push(track.rect);
        }
        if let Some(chip) = self.scrollbar.chip.rect {
            let look = Look { base: ButtonLook::Plain, pointer: self.scrollbar.chip.pointer };
            canvas.fill(chip, self.resolver.background()); // for the round corners, painted again
            form::button(canvas, chip, strings::SCROLL_TO_BOTTOM, look);
            damage.push(chip);
        }
    }

    /// The thumb, a mark over half the width for each prompt and one over all of it for each
    /// match, so they are told apart without their colors.
    fn paint_track(&self, canvas: &mut Canvas<'_, '_>, track: &Track) {
        let chrome = canvas.theme.chrome;
        canvas.fill(track.rect, self.resolver.background());
        let is_held = self.scrollbar.pointer != Pointer::Away;
        canvas.fill(track.thumb, if is_held { chrome.muted } else { chrome.tertiary });
        let height = canvas.scale.px(MARK_LINE).min(track.rect.height);
        let last = track.rect.bottom().saturating_sub(height);
        let mark = |line, width| {
            let y = track.y_of(line).min(last);
            Rect { y, width, height, ..track.rect }
        };
        // The lines that went out of the history since the last answer have no place.
        let is_kept = |line: &u64| *line >= track.first;
        for line in self.scrollbar.prompts.iter().filter(|line| is_kept(line)) {
            canvas.fill(mark(*line, track.rect.width.div_ceil(2)), chrome.accent);
        }
        let colors = self.resolver.colors();
        let yellow = colors.palette.get(MATCH_COLOR).copied().unwrap_or(colors.foreground);
        for line in self.match_lines().filter(is_kept) {
            canvas.fill(mark(line, track.rect.width), yellow);
        }
    }
}

/// The right edge of the columns of `grid`.
fn text_end(grid: &Grid) -> u32 {
    u32::from(grid.cols).saturating_mul(grid.metrics.width).saturating_add(grid.x)
}

/// What a press took.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Grab {
    /// The thumb, that many pixels under its top.
    Thumb(u32),
    /// The chip.
    Chip,
}

#[cfg(test)]
mod tests;
