//! The notification of files that could not be used and were set aside (`docs/02` §10 "UI
//! notification with path", `docs/09` §12 "Config corrupt"): a card over the end of the panes
//! that names each file and its backup, with *Open backup folder* and *Dismiss*.

use ferrum_render::Rect;

use crate::action::Command;
use crate::draw::{Canvas, UiText};
use crate::geometry::{Point, Scale, inset};
use crate::model::SetAsideFile;
use crate::strings;
use crate::tokens;
use crate::widgets::form::{self, ButtonLook, Focus, Interaction};
use crate::wrap::{cells, wrapped};

/// The files a card names; it says how many more there are.
const MOST_FILES: usize = 4;
/// Its width in logical pixels where there is room: a path of a home directory in one row.
const WIDTH: u32 = 560;

/// The card.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct SetAsideCard {
    lines: Vec<String>,
    /// Its buttons, by the command each runs.
    buttons: [(Command, &'static str, Rect); 2],
    rect: Rect,
    /// The rows of the text: where, the cells of one and its height.
    text: (Rect, usize, u32),
}

impl SetAsideCard {
    /// The card of `files`; `None` for none.
    pub fn of(files: &[SetAsideFile]) -> Option<Self> {
        if files.is_empty() {
            return None;
        }
        let mut lines = vec![strings::SET_ASIDE.to_owned()];
        for file in files.iter().take(MOST_FILES) {
            lines.push(file.path.clone());
            lines.push(strings::SET_ASIDE_BACKUP.replace(strings::NAME, &file.backup));
        }
        if let Some(more) = files.len().checked_sub(MOST_FILES).filter(|more| *more > 0) {
            lines.push(strings::SET_ASIDE_MORE.replace(strings::COUNT, &more.to_string()));
        }
        let button = |command, label| (command, label, Rect::default());
        let buttons = [
            button(Command::OpenBackupFolder, strings::OPEN_BACKUP_FOLDER),
            button(Command::DismissNotice, strings::DISMISS),
        ];
        Some(Self { lines, buttons, rect: Rect::default(), text: Default::default() })
    }

    /// What it says.
    pub fn lines(&self) -> &[String] {
        &self.lines
    }

    /// Places it at the bottom right of `panes`, or of the whole window `area` when it has no
    /// room there, with buttons `row` high.
    pub fn lay_out(
        &mut self,
        (panes, area): (Rect, Rect),
        (scale, row): (Scale, u32),
        text: &UiText,
    ) {
        let margin = scale.px(tokens::SPACING * 3);
        let size = |area: Rect| {
            let width = scale.px(WIDTH).min(inset(area, margin, margin).width);
            (width, self.height(width, (scale, row), text))
        };
        let (mut within, mut wanted) = (inset(panes, margin, margin), size(panes));
        if wanted.1 > within.height {
            (within, wanted) = (area, (area.width, self.height(area.width, (scale, row), text)));
        }
        let end = Point::new(within.right(), within.bottom());
        self.rect = crate::overlay::anchored(within, wanted, end);
        let pad = scale.px(tokens::SPACING * 2);
        let inner = inset(self.rect, pad, pad);
        let mut right = inner.right();
        for (_, label, place) in self.buttons.iter_mut().rev() {
            let width = form::button_width(label, pad, text).min(right.saturating_sub(inner.x));
            let x = right.saturating_sub(width);
            *place = Rect { x, y: inner.bottom().saturating_sub(row), width, height: row };
            right = x.saturating_sub(pad).max(inner.x);
        }
        let above = Rect { height: inner.height.saturating_sub(row.saturating_add(pad)), ..inner };
        self.text = (above, cells(inner.width, text), line_height(scale));
    }

    /// The height its whole text and the buttons take in `width`.
    fn height(&self, width: u32, (scale, row): (Scale, u32), text: &UiText) -> u32 {
        let pad = scale.px(tokens::SPACING * 2);
        let cols = cells(width.saturating_sub(pad.saturating_mul(2)), text);
        let rows = u32::try_from(self.rows(cols).count()).unwrap_or(u32::MAX);
        rows.saturating_mul(line_height(scale))
            .saturating_add(row)
            .saturating_add(pad.saturating_mul(3))
    }

    /// Its text in rows of `cols` cells, each with the number of its line.
    fn rows(&self, cols: usize) -> impl Iterator<Item = (usize, &str)> {
        let lines = self.lines.iter().enumerate();
        lines.flat_map(move |(line, text)| wrapped(text, cols).map(move |row| (line, row)))
    }

    /// Where it is.
    pub fn rect(&self) -> Rect {
        self.rect
    }

    /// Its buttons, in order.
    pub fn buttons(&self) -> impl Iterator<Item = Command> + '_ {
        self.buttons.iter().map(|(command, ..)| *command)
    }

    /// The button at `point`.
    pub fn hit(&self, point: Point) -> Option<Command> {
        self.buttons.iter().find(|(.., rect)| point.is_in(*rect)).map(|(command, ..)| *command)
    }

    /// Paints it, its buttons as `state` says.
    pub fn paint(&self, canvas: &mut Canvas<'_, '_>, state: &Interaction<Command>) {
        form::panel_again(canvas, self.rect);
        let chrome = canvas.theme.chrome;
        let (area, cols, height) = self.text;
        let mut rows = form::Rows::new(area, height, 0);
        for (line, part) in self.rows(cols) {
            let row = rows.next_row();
            if row.bottom() > area.bottom() {
                break; // a window too low for it: the folder has the rest
            }
            let color = match line {
                0 => chrome.warning,
                line if line % 2 == 1 => chrome.text,
                _ => chrome.muted,
            };
            canvas.text(part, row.x, row, form::body(color));
        }
        for (command, label, rect) in self.buttons {
            let is_main = command == Command::OpenBackupFolder;
            let base = if is_main { ButtonLook::Primary } else { ButtonLook::Plain };
            form::button(canvas, rect, label, state.look(command, base));
            if state.focus_of(command) == Focus::Focused {
                canvas.focus_ring(rect);
            }
        }
    }
}

/// The height of a row of text.
fn line_height(scale: Scale) -> u32 {
    scale.px(tokens::TYPE_BODY).saturating_add(scale.px(tokens::SPACING))
}
