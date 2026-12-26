//! The search bar (`docs/09` §5: "overlay top-right of the pane; regex and case toggles;
//! next/prev"): the query, what was found, the toggles, the steps and the close button. The window
//! (`window/search.rs`) runs what they do; this is what they are, where, and how they look.

use ferrum_proto::{SearchOptions, SessionId};
use ferrum_render::Rect;

use crate::draw::{Canvas, TextSize, TextStyleSpec, UiText};
use crate::geometry::{Point, Scale, inset};
use crate::icons::{self, Arrow, ControlGlyph, Pen};
use crate::strings;
use crate::terminal::view::find::Summary;
use crate::text_input::{Cap, TextInput};
use crate::tokens;
use crate::widgets::form::{self, ButtonLook, Element, Interaction};

/// Longest query in bytes: far past any line a user searches for, and small in a frame.
const MAX_QUERY_BYTES: usize = 1024;
/// Narrowest query input in logical pixels: about eight characters. A narrower pane hides the
/// count and then the buttons, which all have a shortcut.
const MIN_INPUT_WIDTH: u32 = 80;

/// A control of the bar.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) enum Part {
    /// The query.
    Query,
    /// Match case.
    Case,
    /// The query is a regular expression.
    Regex,
    /// To the match before.
    Older,
    /// To the match after.
    Newer,
    /// Close the bar.
    Close,
}

impl Part {
    /// The buttons from the right edge, and the order they stay in while the pane narrows.
    const BUTTONS: [Self; 5] = [Self::Close, Self::Newer, Self::Older, Self::Regex, Self::Case];
}

/// The open search bar.
#[derive(Debug)]
pub(crate) struct SearchBar {
    /// The session searched.
    pub(crate) session: SessionId,
    /// The query.
    pub(crate) input: TextInput,
    /// The toggles.
    pub(crate) options: SearchOptions,
    /// What the pointer and the keyboard are on.
    pub(crate) state: Interaction<Part>,
    elements: Vec<Element<Part>>,
    rect: Rect,
    /// The count, or why there is none.
    label: String,
    label_rect: Rect,
}

impl SearchBar {
    /// An empty bar for `session`, with the keyboard in its query.
    pub(crate) fn new(session: SessionId, options: SearchOptions) -> Self {
        Self {
            session,
            input: TextInput::with_cap("", Cap::Bytes(MAX_QUERY_BYTES)),
            options,
            state: Interaction { focused: Some(Part::Query), ..Interaction::default() },
            elements: Vec::new(),
            rect: Rect::default(),
            label: String::new(),
            label_rect: Rect::default(),
        }
    }

    /// Where it is.
    pub(crate) fn rect(&self) -> Rect {
        self.rect
    }

    /// Where the query is (the input method's window goes there).
    pub(crate) fn query_rect(&self) -> Rect {
        self.elements
            .iter()
            .find(|element| element.id() == Some(Part::Query))
            .map_or(self.rect, Element::rect)
    }

    /// The control at `point`.
    pub(crate) fn hit(&self, point: Point) -> Option<Part> {
        Element::hit(&self.elements, point)
    }

    /// Tab: the next control.
    pub(crate) fn step(&mut self, step: form::Step) {
        self.state.step(self.elements.iter().filter_map(Element::id), step);
    }

    /// The text of the count.
    pub(crate) fn label(&self) -> &str {
        &self.label
    }

    /// Says what was found.
    pub(crate) fn set_summary(&mut self, summary: Summary) {
        self.label.clear();
        match summary {
            Summary::Waiting => {}
            Summary::Invalid => self.label.push_str(strings::SEARCH_INVALID),
            Summary::NoMatch => self.label.push_str(strings::SEARCH_NOTHING),
            Summary::Matches { current, total, has_more } => {
                let template =
                    if has_more { strings::SEARCH_COUNT_MORE } else { strings::SEARCH_COUNT };
                strings::fill(template, total, &mut self.label);
                self.label = self.label.replace(strings::INDEX, &current.to_string());
            }
        }
    }

    /// Lays it out at the top right of `pane`, `width` logical pixels wide or as wide as the pane
    /// lets it, leaving `margin` physical pixels free at the right for the scrollbar.
    pub(crate) fn layout(&mut self, pane: Rect, width: u32, margin: u32, place: &Place<'_>) {
        let step = place.scale.px(tokens::SPACING);
        let room = inset(pane, step, step);
        let room = Rect { width: room.width.saturating_sub(margin), ..room };
        let width = place.scale.px(width).min(room.width);
        let height = place.button.saturating_add(step.saturating_mul(2)).min(room.height);
        self.rect = Rect { x: room.right().saturating_sub(width), width, height, ..room };
        let mut rest = inset(self.rect, step, step);
        self.elements.clear();
        let least = place.scale.px(MIN_INPUT_WIDTH);
        let cell = place.button.saturating_add(step);
        for id in Part::BUTTONS {
            if rest.width < least.saturating_add(cell) {
                break;
            }
            let x = rest.right().saturating_sub(place.button);
            self.elements
                .push(Element::Control { rect: Rect { x, width: place.button, ..rest }, id });
            rest.width -= cell;
        }
        let label = place.text.width(&self.label, TextSize::Small);
        let taken = label.saturating_add(step.saturating_mul(2));
        self.label_rect = Rect { width: 0, ..rest };
        if label > 0 && rest.width >= least.saturating_add(taken) {
            rest.width -= taken;
            let x = rest.right().saturating_add(step);
            self.label_rect = Rect { x, width: label, ..rest };
        }
        self.elements.push(Element::Control { rect: rest, id: Part::Query });
        self.elements.reverse(); // Tab goes from the query to the close button
        self.state.focused = self
            .state
            .focused
            .filter(|focused| self.elements.iter().any(|e| e.id() == Some(*focused)));
        self.state.focused.get_or_insert(Part::Query);
    }

    /// Paints it.
    pub(crate) fn paint(&self, canvas: &mut Canvas<'_, '_>) {
        form::panel_again(canvas, self.rect);
        let chrome = canvas.theme.chrome;
        for element in &self.elements {
            let Element::Control { rect, id } = element else { continue };
            match id {
                Part::Query => {
                    form::input(canvas, *rect, &self.input, self.state.focus_of(Part::Query));
                    if self.input.text().is_empty() && self.input.preedit().is_none() {
                        let x = rect.x.saturating_add(canvas.scale.px(tokens::SPACING * 2));
                        canvas.text(strings::HINT_SEARCH, x, *rect, form::body(chrome.tertiary));
                    }
                }
                button => self.paint_button(canvas, *rect, *button),
            }
        }
        let style = TextStyleSpec {
            size: TextSize::Small,
            weight: tokens::WEIGHT_BODY,
            color: chrome.muted,
        };
        canvas.text(&self.label, self.label_rect.x, self.label_rect, style);
        self.state.paint_ring(canvas, &self.elements, |id| id == Part::Query);
    }

    fn paint_button(&self, canvas: &mut Canvas<'_, '_>, rect: Rect, id: Part) {
        let is_on = match id {
            Part::Case => self.options.is_case_sensitive,
            Part::Regex => self.options.is_regex,
            _ => false,
        };
        let base = if is_on { ButtonLook::Selected } else { ButtonLook::Plain };
        let label = match id {
            Part::Case => strings::SEARCH_CASE,
            Part::Regex => strings::SEARCH_REGEX,
            _ => "",
        };
        form::button(canvas, rect, label, self.state.look(id, base));
        let color = canvas.theme.chrome.text;
        let arrow = icons::arrow_in(rect, canvas.metric(canvas.metrics.disclosure_arrow.get()));
        match id {
            Part::Older => icons::arrow(canvas.target, arrow, Arrow::Up, color),
            Part::Newer => icons::arrow(canvas.target, arrow, Arrow::Down, color),
            Part::Close => {
                let side = canvas.metric(canvas.metrics.control_glyph.get());
                let pen = Pen { side, line: canvas.scale.line(1) };
                icons::control(canvas.target, rect, ControlGlyph::Close, color, pen);
            }
            _ => {}
        }
    }
}

/// What the layout measures with.
pub(crate) struct Place<'a> {
    /// Physical pixels per logical pixel.
    pub(crate) scale: Scale,
    /// Side of a button, physical.
    pub(crate) button: u32,
    /// The chrome's text.
    pub(crate) text: &'a UiText,
}
