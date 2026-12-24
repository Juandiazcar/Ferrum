//! The custom titlebar (`FR-UI-012`, `docs/09` §1.1): app mark and project name on the left, the
//! *Search or run a command* button center-right, window controls on the right (not on macOS,
//! where the native traffic lights stay at the left). The empty area is the drag region;
//! double-click toggles maximize; right-click opens the window menu.

use std::time::{Duration, Instant};

use ferrum_render::{Rect, Rgb};

use crate::action::{Action, Command, CursorIcon};
use crate::draw::{Canvas, TextSize, TextStyleSpec};
use crate::geometry::{Point, Scale, split_left, split_right};
use crate::icons::{self, ControlGlyph, Pen};
use crate::layout::{Platform, WindowState};
use crate::strings;
use crate::theme::blend;
use crate::tokens;
use crate::widgets::{Click, PointerButton};

/// A whole, for the tint percentages.
const PERCENT: u8 = 100;

/// A part of the titlebar.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum TitleHit {
    /// The minimize control.
    Minimize,
    /// The maximize/restore control.
    Maximize,
    /// The close control.
    Close,
    /// The palette button.
    Search,
    /// The drag region.
    Drag,
}

/// The titlebar's state.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Titlebar {
    platform: Platform,
    /// Height of the palette button in logical pixels (`appearance.chrome.button_height`).
    button_height: u32,
    hovered: Option<TitleHit>,
    pressed: Option<TitleHit>,
    /// The part with keyboard focus, which shows the focus ring (`docs/09` §10).
    focused: Option<TitleHit>,
    last_click: Option<Instant>,
}

/// Where the titlebar's parts are.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Parts {
    title: Rect,
    search: Rect,
    minimize: Rect,
    maximize: Rect,
    close: Rect,
}

impl Parts {
    /// The rectangle of a part that takes keyboard focus.
    fn rect(&self, hit: TitleHit) -> Option<Rect> {
        match hit {
            TitleHit::Search => Some(self.search),
            TitleHit::Minimize => Some(self.minimize),
            TitleHit::Maximize => Some(self.maximize),
            TitleHit::Close => Some(self.close),
            TitleHit::Drag => None,
        }
    }
}

impl Titlebar {
    /// See [`Self::new`].
    pub fn set_button_height(&mut self, button_height: u32) {
        self.button_height = button_height;
    }

    /// A titlebar for `platform` whose palette button is `button_height` logical pixels tall.
    pub fn new(platform: Platform, button_height: u32) -> Self {
        Self {
            platform,
            button_height,
            hovered: None,
            pressed: None,
            focused: None,
            last_click: None,
        }
    }

    fn parts(&self, strip: Rect, scale: Scale, search_width: u32) -> Parts {
        let control = scale.px(tokens::CONTROL_WIDTH);
        let (controls, rest) = match self.platform {
            Platform::Mac => (Rect { width: 0, x: strip.right(), ..strip }, strip),
            Platform::Other => split_right(strip, control.saturating_mul(3)),
        };
        let (minimize, more) = split_left(controls, control.min(controls.width));
        let (maximize, close) = split_left(more, control.min(more.width));
        let gap = scale.px(tokens::SPACING * 4);
        let lead = match self.platform {
            Platform::Mac => scale.px(tokens::TRAFFIC_LIGHTS_WIDTH + tokens::TITLE_INSET),
            Platform::Other => scale.px(tokens::TITLE_INSET),
        };
        let (_, title) = split_left(rest, lead);
        let (search_area, title) = split_right(title, search_width.saturating_add(gap));
        let height = scale.px(self.button_height);
        let search = Rect {
            x: search_area.x,
            y: strip.y.saturating_add(strip.height.saturating_sub(height) / 2),
            width: search_width.min(search_area.width),
            height,
        };
        Parts { title, search, minimize, maximize, close }
    }

    /// Where the title goes: in `area`, and in fullscreen on macOS also in the room of the traffic
    /// lights, which are hidden then.
    fn title_area(&self, area: Rect, scale: Scale, state: WindowState) -> Rect {
        if self.platform != Platform::Mac || state != WindowState::Fullscreen {
            return area;
        }
        let lights = scale.px(tokens::TRAFFIC_LIGHTS_WIDTH).min(area.x);
        Rect { x: area.x - lights, width: area.width.saturating_add(lights), ..area }
    }

    fn search_width(text_width: u32, scale: Scale) -> u32 {
        text_width.saturating_add(scale.px(tokens::SPACING * 6))
    }

    /// The part under `point`.
    pub fn hit(
        &self,
        strip: Rect,
        scale: Scale,
        search_text_width: u32,
        point: Point,
    ) -> Option<TitleHit> {
        if !point.is_in(strip) {
            return None;
        }
        let parts = self.parts(strip, scale, Self::search_width(search_text_width, scale));
        let hit = [
            (parts.minimize, TitleHit::Minimize),
            (parts.maximize, TitleHit::Maximize),
            (parts.close, TitleHit::Close),
            (parts.search, TitleHit::Search),
        ]
        .into_iter()
        .find_map(|(rect, hit)| point.is_in(rect).then_some(hit));
        Some(hit.unwrap_or(TitleHit::Drag))
    }

    /// The pointer moved over `hit` (or left the titlebar); `true` when the look changed.
    pub fn hover(&mut self, hit: Option<TitleHit>, out: &mut Vec<Action>) -> bool {
        let cursor = match hit {
            Some(TitleHit::Drag) | None => CursorIcon::Default,
            Some(_) => CursorIcon::Pointer,
        };
        let changed = self.hovered != hit;
        if changed {
            out.push(Action::SetCursor(cursor));
        }
        self.hovered = hit;
        changed
    }

    /// A button went down on `hit` at `at`.
    pub fn press(
        &mut self,
        hit: TitleHit,
        click: Click,
        double_click: Duration,
        out: &mut Vec<Action>,
    ) {
        let Click { button, point, at } = click;
        match (hit, button) {
            (TitleHit::Drag, PointerButton::Left) => {
                let is_double =
                    self.last_click.is_some_and(|last| at.duration_since(last) <= double_click);
                self.last_click = if is_double { None } else { Some(at) };
                out.push(if is_double { Action::ToggleMaximize } else { Action::DragWindow });
            }
            (TitleHit::Drag, PointerButton::Right) => out.push(Action::WindowMenu(point)),
            (_, PointerButton::Left) => self.pressed = Some(hit),
            _ => {}
        }
    }

    /// The left button went up on `hit`: a control or button pressed and released over the
    /// same part acts.
    pub fn release(&mut self, hit: Option<TitleHit>, out: &mut Vec<Action>) {
        let pressed = self.pressed.take();
        if pressed.is_none() || pressed != hit {
            return;
        }
        if let Some(hit) = hit {
            self.activate(hit, out);
        }
    }

    /// `hit` acts: a click released over it, or Enter/Space while it has keyboard focus.
    pub fn activate(&self, hit: TitleHit, out: &mut Vec<Action>) {
        out.push(match hit {
            TitleHit::Minimize => Action::Minimize,
            TitleHit::Maximize => Action::ToggleMaximize,
            TitleHit::Close => Action::CloseWindow,
            TitleHit::Search => Action::Command(Command::CommandPalette),
            TitleHit::Drag => return,
        });
    }

    /// The parts that take keyboard focus, in Tab order: the palette button, then the window
    /// controls where Ferrum draws them.
    pub fn stops(&self) -> &'static [TitleHit] {
        match self.platform {
            Platform::Mac => &[TitleHit::Search],
            Platform::Other => {
                &[TitleHit::Search, TitleHit::Minimize, TitleHit::Maximize, TitleHit::Close]
            }
        }
    }

    /// Shows the focus ring on `hit` (`None`: nowhere).
    pub fn set_focus(&mut self, hit: Option<TitleHit>) {
        self.focused = hit;
    }

    /// Paints the titlebar into `strip`.
    pub fn paint(
        &self,
        canvas: &mut Canvas<'_, '_>,
        strip: Rect,
        project: &str,
        state: WindowState,
    ) {
        let chrome = canvas.theme.chrome;
        let scale = canvas.scale;
        canvas.fill(strip, chrome.chrome_bg);
        let hairline = scale.line(1);
        canvas.fill(
            Rect { y: strip.bottom().saturating_sub(hairline), height: hairline, ..strip },
            chrome.border,
        );
        let search_text = canvas.text.width(strings::SEARCH_OR_RUN, TextSize::Small);
        let parts = self.parts(strip, scale, Self::search_width(search_text, scale));
        paint_title(canvas, self.title_area(parts.title, scale, state), project);
        self.paint_search(canvas, parts.search);
        self.paint_controls(canvas, &parts, state);
        if let Some(rect) = self.focused.and_then(|hit| parts.rect(hit)) {
            canvas.focus_ring(rect);
        }
    }

    /// Paints the window controls (Linux and Windows).
    fn paint_controls(&self, canvas: &mut Canvas<'_, '_>, parts: &Parts, state: WindowState) {
        let chrome = canvas.theme.chrome;
        let scale = canvas.scale;
        if self.platform == Platform::Other {
            let maximize = match state {
                WindowState::Normal => ControlGlyph::Maximize,
                WindowState::Maximized | WindowState::Fullscreen => ControlGlyph::Restore,
            };
            let pen = Pen {
                side: canvas.metric(canvas.metrics.control_glyph.get()),
                line: scale.line(1),
            };
            for (rect, glyph, hit) in [
                (parts.minimize, ControlGlyph::Minimize, TitleHit::Minimize),
                (parts.maximize, maximize, TitleHit::Maximize),
                (parts.close, ControlGlyph::Close, TitleHit::Close),
            ] {
                if let Some(background) = self.control_fill(canvas, hit) {
                    canvas.fill(rect, background);
                }
                icons::control(canvas.target, rect, glyph, chrome.text, pen);
            }
        }
    }

    /// The fill of a control or button: pressed (the accent tint; close darkens its red),
    /// hovered (the text tint; close turns red) or none (`docs/09` §10: hover and pressed states).
    fn control_fill(&self, canvas: &Canvas<'_, '_>, hit: TitleHit) -> Option<Rgb> {
        let chrome = canvas.theme.chrome;
        let metrics = canvas.metrics;
        let hovered = self.hovered == Some(hit);
        let pressed = self.pressed == Some(hit) && hovered;
        let selected = metrics.selected_tint.get();
        match (pressed, hovered, hit) {
            (true, _, TitleHit::Close) => {
                Some(blend(chrome.danger, chrome.chrome_bg, PERCENT.saturating_sub(selected)))
            }
            (true, ..) => Some(blend(chrome.accent, chrome.chrome_bg, selected)),
            (false, true, TitleHit::Close) => Some(chrome.danger),
            (false, true, _) => {
                Some(blend(chrome.text, chrome.chrome_bg, metrics.hover_tint.get()))
            }
            (false, false, _) => None,
        }
    }

    fn paint_search(&self, canvas: &mut Canvas<'_, '_>, rect: Rect) {
        let chrome = canvas.theme.chrome;
        let fill = self.control_fill(canvas, TitleHit::Search).unwrap_or(chrome.chrome_bg);
        canvas.rounded(rect, tokens::RADIUS, fill, Some(chrome.border));
        let x = rect.x.saturating_add(canvas.scale.px(tokens::SPACING * 3));
        let style = TextStyleSpec {
            size: TextSize::Small,
            weight: tokens::WEIGHT_BODY,
            color: chrome.muted,
        };
        canvas.text(strings::SEARCH_OR_RUN, x, rect, style);
    }
}

fn paint_title(canvas: &mut Canvas<'_, '_>, area: Rect, project: &str) {
    let chrome = canvas.theme.chrome;
    {
        let scale = canvas.scale;
        let mark = scale.px(tokens::TYPE_HEADING);
        let mark_y = area.y.saturating_add(area.height.saturating_sub(mark) / 2);
        icons::app_mark(canvas.target, (area.x, mark_y), mark, chrome.accent, chrome.text);
        let mut x = area.x.saturating_add(mark).saturating_add(scale.px(tokens::SPACING * 2));
        let wordmark = TextStyleSpec {
            size: TextSize::Body,
            weight: tokens::WEIGHT_EMPHASIS,
            color: chrome.text,
        };
        x = x.saturating_add(canvas.text(strings::WORDMARK, x, area, wordmark));
        if project.is_empty() {
            return;
        }
        let gap = scale.px(tokens::SPACING * 2);
        let muted = TextStyleSpec {
            size: TextSize::Body,
            weight: tokens::WEIGHT_BODY,
            color: chrome.muted,
        };
        x = x.saturating_add(gap);
        x = x
            .saturating_add(canvas.text(strings::TITLE_SEPARATOR, x, area, muted))
            .saturating_add(gap);
        let name = TextStyleSpec {
            size: TextSize::Body,
            weight: tokens::WEIGHT_PROJECT,
            color: chrome.text,
        };
        canvas.text(project, x, area, name);
    }
}

#[cfg(test)]
mod tests;
