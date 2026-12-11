//! The pieces the sidebar's overlays are made of (`docs/02` §7: `Dialog`, `ContextMenu`,
//! `TextInput`, `ColorPicker`): a laid-out element list that is hit-tested and painted the same
//! way, and how a panel, a label, a text input, a button and a color swatch look.

use ferrum_render::{Rect, Rgb};

use crate::draw::{Canvas, TextSize, TextStyleSpec};
use crate::geometry::Point;
use crate::text_input::TextInput;
use crate::theme::blend;
use crate::tokens;

/// Width of a text input's caret in logical pixels: the 1 px hairline of the chrome.
const CARET: u32 = 1;

/// Whether a text input has the keyboard.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Focus {
    /// It has: accent border and caret.
    Focused,
    /// It has not.
    Blurred,
}

/// Whether a swatch is the chosen one.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Mark {
    /// Chosen: outlined in the accent.
    Chosen,
    /// Under the pointer or held: outlined in the text color.
    Hovered,
    /// Not chosen.
    Plain,
}

/// How a button looks.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ButtonLook {
    /// A plain button.
    Plain,
    /// The pointer is over it.
    Hovered,
    /// The dialog's main action (`docs/09` §9: weight 800 for primary buttons).
    Primary,
    /// Selected among options (a recipe preset).
    Selected,
    /// The button is held down.
    Pressed,
    /// Not available now.
    Disabled,
}

/// One laid-out element of an overlay; `Id` names what it does.
#[derive(Debug, Clone, PartialEq)]
pub enum Element<Id> {
    /// Text that does nothing.
    Label {
        /// Where.
        rect: Rect,
        /// What.
        text: String,
        /// How.
        style: TextStyleSpec,
    },
    /// A clickable element (button, swatch, list row, text input) and its look.
    Control {
        /// Where.
        rect: Rect,
        /// What it does.
        id: Id,
    },
}

impl<Id: Copy> Element<Id> {
    /// The control at `point` among `elements`.
    pub fn hit(elements: &[Self], point: Point) -> Option<Id> {
        elements.iter().find_map(|element| match element {
            Self::Control { rect, id } if point.is_in(*rect) => Some(*id),
            _ => None,
        })
    }
}

/// Paints a panel: a rounded rectangle in the chrome background with the border color.
pub fn panel(canvas: &mut Canvas<'_, '_>, rect: Rect) {
    let chrome = canvas.theme.chrome;
    canvas.rounded(rect, tokens::RADIUS, chrome.chrome_bg, Some(chrome.border));
}

/// Body text in `color`.
pub fn body(color: Rgb) -> TextStyleSpec {
    TextStyleSpec { size: TextSize::Body, weight: tokens::WEIGHT_BODY, color }
}

/// Paints a button with `label` centered.
pub fn button(canvas: &mut Canvas<'_, '_>, rect: Rect, label: &str, look: ButtonLook) {
    let chrome = canvas.theme.chrome;
    let hover = canvas.metrics.hover_tint.get();
    let (fill, color, weight) = match look {
        ButtonLook::Plain => (chrome.chrome_bg, chrome.text, tokens::WEIGHT_LABEL),
        ButtonLook::Hovered => {
            (blend(chrome.text, chrome.chrome_bg, hover), chrome.text, tokens::WEIGHT_LABEL)
        }
        ButtonLook::Primary => (chrome.accent, chrome.chrome_bg, tokens::WEIGHT_EMPHASIS),
        ButtonLook::Selected | ButtonLook::Pressed => {
            let tint = canvas.metrics.selected_tint.get();
            (blend(chrome.accent, chrome.chrome_bg, tint), chrome.text, tokens::WEIGHT_LABEL)
        }
        ButtonLook::Disabled => (chrome.chrome_bg, chrome.tertiary, tokens::WEIGHT_LABEL),
    };
    canvas.rounded(rect, tokens::RADIUS, fill, Some(chrome.border));
    let width = canvas.text.width(label, TextSize::Body);
    let x = rect.x.saturating_add(rect.width.saturating_sub(width) / 2);
    canvas.text(label, x, rect, TextStyleSpec { size: TextSize::Body, weight, color });
}

/// Paints a text input; a focused one shows the accent border, its preedit and its caret, and
/// scrolls so the caret stays visible.
pub fn input(canvas: &mut Canvas<'_, '_>, rect: Rect, input: &TextInput, focus: Focus) {
    let chrome = canvas.theme.chrome;
    let border = if focus == Focus::Focused { chrome.accent } else { chrome.border };
    canvas.rounded(rect, tokens::RADIUS, chrome.status_bg, Some(border));
    let pad = canvas.scale.px(tokens::SPACING * 2);
    let inner = Rect {
        x: rect.x.saturating_add(pad),
        width: rect.width.saturating_sub(pad.saturating_mul(2)),
        ..rect
    };
    let before = input.text().get(..input.cursor()).unwrap_or_default();
    let preedit = input.preedit().map_or("", |p| p.text.as_str());
    let caret = canvas
        .text
        .width(before, TextSize::Body)
        .saturating_add(canvas.text.width(preedit, TextSize::Body));
    let shift = caret.saturating_sub(inner.width.saturating_sub(canvas.scale.px(CARET)));
    let x = inner.x.saturating_sub(shift);
    let style = body(chrome.text);
    let after = input.text().get(input.cursor()..).unwrap_or_default();
    let mut at = x.saturating_add(canvas.text(before, x, inner, style));
    if !preedit.is_empty() {
        at = at.saturating_add(canvas.text(preedit, at, inner, body(chrome.accent)));
    }
    canvas.text(after, at, inner, style);
    if focus == Focus::Focused {
        let caret_x = x.saturating_add(caret);
        if caret_x < inner.right() {
            let height = canvas.scale.px(tokens::TYPE_BODY);
            let line = crate::geometry::center_y(inner, height);
            canvas.fill(Rect { x: caret_x, width: canvas.scale.line(CARET), ..line }, chrome.text);
        }
    }
}

/// Paints a color swatch; the selected one has an accent outline.
pub fn swatch(canvas: &mut Canvas<'_, '_>, rect: Rect, color: Rgb, mark: Mark) {
    canvas.fill(rect, color);
    let outline = match mark {
        Mark::Chosen => canvas.theme.chrome.accent,
        Mark::Hovered => canvas.theme.chrome.text,
        Mark::Plain => return,
    };
    let line = canvas.scale.line(canvas.metrics.focus_border.get().into());
    crate::icons::outline(canvas.target, rect, line, outline);
}

/// Rows of `height` from the top of `area`, `gap` apart: the next row's rectangle.
#[derive(Debug, Clone, Copy)]
pub struct Rows {
    area: Rect,
    y: u32,
    height: u32,
    gap: u32,
}

impl Rows {
    /// Rows inside `area`.
    pub fn new(area: Rect, height: u32, gap: u32) -> Self {
        Self { area, y: area.y, height, gap }
    }

    /// The next row.
    pub fn next_row(&mut self) -> Rect {
        let rect = Rect { y: self.y, height: self.height, ..self.area };
        self.y = self.y.saturating_add(self.height).saturating_add(self.gap);
        rect
    }
}

/// `rect` cut into cells from the left: each [`Cells::take`] returns a cell of `width` and moves
/// past it and a gap.
#[derive(Debug, Clone, Copy)]
pub struct Cells {
    rest: Rect,
    gap: u32,
}

impl Cells {
    /// Cells of `row`, `gap` apart.
    pub fn new(row: Rect, gap: u32) -> Self {
        Self { rest: row, gap }
    }

    /// The next cell of `width` (cut to the room left).
    pub fn take(&mut self, width: u32) -> Rect {
        let width = width.min(self.rest.width);
        let cell = Rect { width, ..self.rest };
        let used = width.saturating_add(self.gap).min(self.rest.width);
        self.rest = Rect {
            x: self.rest.x.saturating_add(used),
            width: self.rest.width - used,
            ..self.rest
        };
        cell
    }

    /// The room left.
    pub fn rest(&self) -> Rect {
        self.rest
    }

    /// The gap between cells.
    pub fn gap(&self) -> u32 {
        self.gap
    }
}

/// Which way Tab moves the keyboard.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Step {
    /// Tab.
    Forward,
    /// Shift+Tab.
    Backward,
}

/// The step of a Tab key (`docs/09` §10: Shift+Tab goes back).
pub fn step_of(modifiers: crate::input::Modifiers) -> Step {
    if modifiers.contains(crate::input::Modifiers::SHIFT) { Step::Backward } else { Step::Forward }
}

/// The pointer and the keyboard on an overlay's controls: what the pointer is over, what it
/// holds down, and what has the keyboard (`docs/09` §10: hover, pressed and focus states).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Interaction<Id> {
    /// Under the pointer.
    pub hovered: Option<Id>,
    /// Held down by the pointer.
    pub pressed: Option<Id>,
    /// With the keyboard.
    pub focused: Option<Id>,
}

impl<Id> Default for Interaction<Id> {
    fn default() -> Self {
        Self { hovered: None, pressed: None, focused: None }
    }
}

impl<Id: Copy + PartialEq> Interaction<Id> {
    /// How the button `id` whose own look is `base` looks now: a disabled one stays disabled,
    /// a held one looks pressed, a hovered plain one looks hovered.
    pub fn look(&self, id: Id, base: ButtonLook) -> ButtonLook {
        match base {
            ButtonLook::Disabled => ButtonLook::Disabled,
            _ if self.pressed == Some(id) => ButtonLook::Pressed,
            ButtonLook::Plain if self.hovered == Some(id) => ButtonLook::Hovered,
            other => other,
        }
    }

    /// Whether `id` has the keyboard.
    pub fn focus_of(&self, id: Id) -> Focus {
        if self.focused == Some(id) { Focus::Focused } else { Focus::Blurred }
    }

    /// Moves the keyboard one control along `elements` (wrapping); the first or last when none
    /// has it.
    pub fn step(&mut self, elements: &[Element<Id>], step: Step) {
        let ids = || elements.iter().filter_map(Element::id);
        let count = ids().count();
        if count == 0 {
            return;
        }
        let at = self.focused.and_then(|focused| ids().position(|id| id == focused));
        let next = match (at, step) {
            (None, Step::Forward) => 0,
            (None, Step::Backward) => count - 1,
            (Some(at), Step::Forward) => (at + 1) % count,
            (Some(at), Step::Backward) => (at + count - 1) % count,
        };
        self.focused = ids().nth(next);
    }

    /// Paints the focus ring around the focused control of `elements`, unless it is a text
    /// input (`is_input`), which shows focus with its border and caret.
    pub fn paint_ring(
        &self,
        canvas: &mut Canvas<'_, '_>,
        elements: &[Element<Id>],
        is_input: impl Fn(Id) -> bool,
    ) {
        let Some(focused) = self.focused.filter(|id| !is_input(*id)) else { return };
        let rect = elements.iter().find_map(|element| match element {
            Element::Control { rect, id } if *id == focused => Some(*rect),
            _ => None,
        });
        if let Some(rect) = rect {
            canvas.focus_ring(rect);
        }
    }
}

impl<Id: Copy> Element<Id> {
    /// The control's id; none for a label.
    pub fn id(&self) -> Option<Id> {
        match self {
            Self::Control { id, .. } => Some(*id),
            Self::Label { .. } => None,
        }
    }

    /// Where it is.
    pub fn rect(&self) -> Rect {
        match self {
            Self::Control { rect, .. } | Self::Label { rect, .. } => *rect,
        }
    }
}

/// Scrolls `elements`, laid out from the top of `body`, up by `offset` pixels and keeps those that
/// then lie inside `body`: a dialog taller than the window scrolls (`docs/09` §3, §10: every
/// control stays reachable).
pub fn scroll_body<Id: Copy>(elements: &mut Vec<Element<Id>>, body: Rect, offset: u32) {
    elements.retain_mut(|element| {
        let rect = element.rect();
        let y = rect.y.saturating_sub(offset);
        let fits = rect.y >= body.y.saturating_add(offset)
            && y.saturating_add(rect.height) <= body.bottom();
        if fits {
            match element {
                Element::Control { rect, .. } | Element::Label { rect, .. } => rect.y = y,
            }
        }
        fits
    });
}

/// The scroll offset that shows `rect` (laid out unscrolled) inside `body`, starting from
/// `offset`.
pub fn reveal(rect: Rect, body: Rect, offset: u32) -> u32 {
    let top = rect.y.saturating_sub(body.y);
    let bottom = rect.bottom().saturating_sub(body.y);
    if top < offset {
        top
    } else if bottom > offset.saturating_add(body.height) {
        bottom.saturating_sub(body.height)
    } else {
        offset
    }
}
