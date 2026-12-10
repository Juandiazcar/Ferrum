//! The frame of a dialog (`docs/02` §7 `Dialog`): a panel `appearance.chrome.dialog_width` wide
//! with its title on the first row, its buttons on the last and a body between them that
//! scrolls when the window is too short for it ([`super::controls::Scroll`]).

use ferrum_render::Rect;

use crate::draw::{TextSize, TextStyleSpec};
use crate::strings;
use crate::tokens;
use crate::widgets::form::{Cells, Element, Rows};

use super::Frame;

/// Padding inside the panel, in 4 px spacing steps.
const PAD_STEPS: u32 = 4;
/// Gap between rows, in 4 px spacing steps.
const GAP_STEPS: u32 = 2;
/// Rows a dialog has besides its body: the title and the buttons.
const FRAME_ROWS: u32 = 2;

/// Where a dialog's parts go.
#[derive(Debug, Clone, Copy)]
pub(super) struct Sheet {
    /// The panel.
    pub(super) rect: Rect,
    /// The title's row.
    pub(super) title: Rect,
    /// The scrolled body's visible part.
    pub(super) body: Rect,
    /// The buttons' row.
    pub(super) footer: Rect,
    /// The body's full height.
    pub(super) content: u32,
    /// Row height and gap.
    pub(super) row: u32,
    pub(super) gap: u32,
}

impl Sheet {
    /// A dialog whose body has `body_rows` rows, `top` below the top of the frame's area.
    pub(super) fn new(frame: &Frame<'_>, body_rows: usize, top: u32) -> Self {
        let (pad, gap, row) = (frame.step(PAD_STEPS), frame.step(GAP_STEPS), frame.row);
        let rows = u32::try_from(body_rows).unwrap_or(u32::MAX);
        let content = row.saturating_add(gap).saturating_mul(rows).saturating_sub(gap);
        let height = row
            .saturating_add(gap)
            .saturating_mul(FRAME_ROWS)
            .saturating_add(content)
            .saturating_add(gap)
            .saturating_add(pad.saturating_mul(2));
        let width = frame.scale.px(u32::from(frame.metrics.dialog_width.get()));
        let rect = super::placed(frame.area, (width, height), top);
        let inner = crate::geometry::inset(rect, pad, pad);
        let title = Rect { height: row, ..inner };
        let footer = Rect { y: inner.bottom().saturating_sub(row), height: row, ..inner };
        let body_y = title.bottom().saturating_add(gap);
        let body = Rect {
            y: body_y,
            height: footer.y.saturating_sub(gap).saturating_sub(body_y),
            ..inner
        };
        Self { rect, title, body, footer, content, row, gap }
    }

    /// Rows of the body, unscrolled.
    pub(super) fn rows(&self) -> Rows {
        Rows::new(Rect { height: self.content, ..self.body }, self.row, self.gap)
    }

    /// The title label.
    pub(super) fn title<Id>(&self, text: &str) -> Element<Id> {
        let style = TextStyleSpec {
            size: TextSize::Title,
            weight: tokens::WEIGHT_PROJECT,
            color: ferrum_render::Rgb::BLACK,
        };
        Element::Label { rect: self.title, text: text.to_owned(), style }
    }

    /// *Cancel* and the main button `main` (labelled `label`), right-aligned on the last row.
    pub(super) fn buttons<Id>(
        &self,
        frame: &Frame<'_>,
        (cancel, main): (Id, Id),
        label: &str,
    ) -> [Element<Id>; 2] {
        let (cancel_width, main_width) =
            (frame.button_width(strings::CANCEL), frame.button_width(label));
        let mut cells = Cells::new(self.footer, self.gap);
        let spacer = self.footer.width.saturating_sub(
            cancel_width.saturating_add(main_width).saturating_add(self.gap.saturating_mul(2)),
        );
        let _spacer = cells.take(spacer);
        [
            Element::Control { rect: cells.take(cancel_width), id: cancel },
            Element::Control { rect: cells.take(main_width), id: main },
        ]
    }
}
