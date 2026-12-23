//! Where the parts of the settings go: the title and the search on top, the sections on the
//! left, the page on the right (names beside their controls, or above them when the page is
//! narrow), the buttons below. The sections and the page scroll on their own.

use ferrum_render::{Rect, Rgb};

use crate::draw::{TextSize, TextStyleSpec};
use crate::geometry;
use crate::overlay::Frame;
use crate::overlay::page::wrapped;
use crate::strings::settings::{self as text, Kind, Section};
use crate::tokens;
use crate::widgets::form::{ButtonLook, Cells, Element, Rows};

use super::lines::{Cell, Face, Line};
use super::{Id, Page, SettingsPanel};

/// Widest panel in logical pixels: a description and its controls side by side without a long
/// way between them.
const MAX_WIDTH: u32 = 960;
/// Width of the sections in logical pixels: the longest name at the body size.
const SECTIONS_WIDTH: u32 = 184;
/// Widest page, in logical pixels, that puts the controls below the names.
const NARROW: u32 = 480;
/// Percent of a wide page the names take.
const NAMES_PERCENT: u32 = 52;

/// Text styles; the painter takes the color from the size and weight.
pub(super) const HEADING: TextStyleSpec = style(TextSize::Title, tokens::WEIGHT_PROJECT);
pub(super) const NAME: TextStyleSpec = style(TextSize::Body, tokens::WEIGHT_LABEL);
pub(super) const HELP: TextStyleSpec = style(TextSize::Small, tokens::WEIGHT_BODY);
pub(super) const PROBLEM: TextStyleSpec = style(TextSize::Small, tokens::WEIGHT_LABEL);

const fn style(size: TextSize, weight: u16) -> TextStyleSpec {
    TextStyleSpec { size, weight, color: Rgb::BLACK }
}

/// Elements and how their controls look.
type Placed = (Vec<Element<Id>>, Vec<(Id, Face)>);

/// The page being laid out, from the top down.
struct Writer<'a> {
    frame: &'a Frame<'a>,
    area: Rect,
    y: u32,
    elements: Vec<Element<Id>>,
    faces: Vec<(Id, Face)>,
}

impl Writer<'_> {
    /// The height of a line of text of `size`.
    fn line(&self, size: TextSize) -> u32 {
        self.frame.step(match size {
            TextSize::Title | TextSize::Heading => 6,
            TextSize::Body => 5,
            TextSize::Small | TextSize::Caption => 4,
        })
    }

    /// `text` wrapped into `area` from its top; the height it took.
    fn text(&mut self, area: Rect, text: &str, style: TextStyleSpec) -> u32 {
        if text.is_empty() {
            return 0;
        }
        let line = self.line(style.size);
        let mut rows = Rows::new(area, line, 0);
        let start = area.y;
        let mut end = start;
        for text in wrapped(text, self.frame.text, area.width) {
            let rect = rows.next_row();
            end = rect.bottom();
            self.elements.push(Element::Label { rect, text, style });
        }
        end - start
    }

    /// `cells` side by side from the top left of `area`, on as many rows as they need; the
    /// height they took.
    fn cells(&mut self, area: Rect, cells: Vec<Cell>) -> u32 {
        let (gap, height) = (self.frame.step(1), self.frame.step(7));
        let has_cells = !cells.is_empty();
        let (mut x, mut y) = (area.x, area.y);
        // What the buttons after a field that takes the rest need.
        let after: u32 = cells
            .iter()
            .filter(|cell| !fills(cell))
            .map(|cell| self.width(cell, area.width).saturating_add(gap))
            .sum();
        for cell in cells {
            let width = if fills(&cell) {
                let left = area.width.saturating_sub(after);
                if left < self.frame.scale.px(120) { area.width } else { left }
            } else {
                self.width(&cell, area.width)
            };
            if x > area.x && x.saturating_add(width) > area.right() {
                (x, y) = (area.x, y.saturating_add(height).saturating_add(gap));
            }
            self.control(Rect::new(x, y, width, height), cell);
            x = x.saturating_add(width).saturating_add(gap);
        }
        if has_cells { y.saturating_add(height) - area.y } else { 0 }
    }

    fn width(&self, cell: &Cell, room: u32) -> u32 {
        let width = match (&cell.face, cell.chars) {
            (_, Some(chars)) => {
                let digit = self.frame.text.width("0", TextSize::Body);
                digit.saturating_mul(chars).saturating_add(self.frame.step(4))
            }
            (Face::Button(label, _), None) => self.frame.button_width(label),
            (Face::Field(_) | Face::Item { .. }, None) => room,
        };
        width.min(room)
    }

    fn control(&mut self, rect: Rect, cell: Cell) {
        self.elements.push(Element::Control { rect, id: cell.id });
        self.faces.push((cell.id, cell.face));
    }

    fn write(&mut self, line: Line) {
        let area = Rect { y: self.y, ..self.area };
        let step = |steps| self.frame.step(steps);
        let (space, height) = match line {
            Line::Heading(text) => {
                let before = if self.y == self.area.y { 0 } else { step(3) };
                let area = Rect { y: area.y.saturating_add(before), ..area };
                (step(2), before + self.text(area, &text, HEADING))
            }
            Line::Note(text) => (step(3), self.text(area, &text, HELP)),
            Line::Cells(cells) => (step(1), self.cells(area, cells)),
            Line::Row { label, help, error, cells } => {
                (step(4), self.row(area, (&label, &help, error.as_deref()), cells))
            }
        };
        self.y = self.y.saturating_add(height).saturating_add(space);
    }

    fn row(
        &mut self,
        area: Rect,
        (label, help, error): (&str, &str, Option<&str>),
        cells: Vec<Cell>,
    ) -> u32 {
        let is_narrow = area.width <= self.frame.scale.px(NARROW);
        let gap = self.frame.step(4);
        let names = if is_narrow || cells.is_empty() {
            area
        } else {
            Rect { width: area.width * NAMES_PERCENT / 100, ..area }
        };
        // Beside a control, the first line of text sits at its middle.
        let inset = if cells.is_empty() || is_narrow { 0 } else { self.frame.step(1) };
        let mut below = Rect { y: names.y.saturating_add(inset), ..names };
        for (text, style) in [(label, NAME), (help, HELP), (error.unwrap_or_default(), PROBLEM)] {
            let height = self.text(below, text, style);
            below.y = below.y.saturating_add(height);
        }
        let left = below.y - area.y;
        let controls = if is_narrow {
            Rect { y: below.y.saturating_add(self.frame.step(1)), ..area }
        } else {
            let x = names.right().saturating_add(gap);
            Rect { x, width: area.right().saturating_sub(x), ..area }
        };
        let used = self.cells(controls, cells);
        left.max(if used == 0 { 0 } else { controls.y - area.y + used })
    }
}

/// Whether `cell` takes what the others leave.
fn fills(cell: &Cell) -> bool {
    cell.chars.is_none() && matches!(cell.face, Face::Field(_))
}

impl SettingsPanel {
    pub(in crate::overlay) fn layout(&mut self, frame: &Frame<'_>) {
        let (pad, gap, row) = (frame.step(4), frame.step(3), frame.step(7));
        let margin = frame.step(4);
        let room = geometry::inset(frame.area, margin, margin);
        let size = (frame.scale.px(MAX_WIDTH), room.height);
        self.rect = crate::overlay::placed(room, size, 0);
        let inner = geometry::inset(self.rect, pad, pad);
        let (top, rest) = geometry::split_top(inner, row);
        let below = row.saturating_add(gap);
        let footer = Rect { y: inner.bottom().saturating_sub(row), height: row, ..inner };
        let middle = Rect {
            y: rest.y.saturating_add(gap),
            height: rest.height.saturating_sub(below).saturating_sub(gap),
            ..inner
        };
        let mut columns = Cells::new(middle, frame.step(6));
        let sections = columns.take(frame.scale.px(SECTIONS_WIDTH).min(middle.width / 3));
        let page = columns.rest();
        let (mut elements, mut faces) = (Vec::new(), Vec::new());
        let title = Rect { width: sections.width, ..top };
        elements.push(Element::Label {
            rect: title,
            text: text::SETTINGS_TITLE.to_owned(),
            style: HEADING,
        });
        let search = Rect { x: page.x, width: page.width, ..top };
        elements.push(Element::Control { rect: search, id: Id::Search });
        faces.push((Id::Search, Face::Field(String::new())));
        self.order = vec![Id::Search];
        for area in [Part::Sections(sections), Part::Page(page)] {
            let (part, part_faces) = self.part(frame, area);
            elements.extend(part);
            faces.extend(part_faces);
        }
        let (footer, footer_faces) = self.footer(frame, footer);
        self.order.extend(footer.iter().filter_map(Element::id));
        elements.extend(footer);
        faces.extend(footer_faces);
        self.controls.elements = elements;
        self.faces = faces;
    }

    /// Lays out the sections or the page and keeps what is in view.
    fn part(&mut self, frame: &Frame<'_>, part: Part) -> Placed {
        let (mut area, lines) = match part {
            Part::Sections(area) => (area, self.section_lines()),
            Part::Page(area) => (area, self.lines()),
        };
        let mut news = None;
        if let (Part::Page(_), Some((text, is_problem))) = (part, &self.news) {
            let height = frame.step(6);
            area.height = area.height.saturating_sub(height);
            let style = if *is_problem { PROBLEM } else { HELP };
            let rect = Rect { y: area.bottom(), height, ..area };
            news = Some(Element::Label { rect, text: text.clone(), style });
        }
        let mut writer = Writer { frame, area, y: area.y, elements: Vec::new(), faces: Vec::new() };
        let mut rows = Vec::with_capacity(lines.len());
        for line in lines {
            rows.push(writer.elements.len());
            writer.write(line);
        }
        let Writer { y, mut elements, faces, .. } = writer;
        self.order.extend(elements.iter().filter_map(Element::id));
        let rect = self.focused_row(&elements, &rows, area.height);
        let scroll = match part {
            Part::Sections(_) => &mut self.sections,
            Part::Page(_) => &mut self.scroll,
        };
        scroll.apply(&mut elements, (area, y.saturating_sub(area.y)), rect);
        elements.extend(news);
        (elements, faces)
    }

    /// What has to be in view for the control with the keyboard: its whole row, with what the row
    /// says, and the list it opened as far as `height` goes. `rows` are the first elements of
    /// the rows.
    fn focused_row(&self, elements: &[Element<Id>], rows: &[usize], height: u32) -> Option<Rect> {
        let focused = self.controls.ui.focused?;
        let at = elements.iter().position(|element| element.id() == Some(focused))?;
        let next = rows.partition_point(|first| *first <= at);
        let has_list = matches!(focused, Id::List(place) if self.open_list == Some(place));
        let end = if has_list { None } else { rows.get(next).copied() };
        let row = elements.get(*rows.get(next.checked_sub(1)?)?..end.unwrap_or(elements.len()))?;
        let control = elements.get(at)?.rect();
        let top = row.iter().map(|element| element.rect().y).min()?;
        let bottom = row.iter().map(|element| element.rect().bottom()).max()?;
        let height = height.min(bottom.saturating_sub(top));
        // A row taller than the page shows from its top, but never without the control.
        let top = top.max(control.bottom().saturating_sub(height));
        Some(Rect { y: top, height, ..control })
    }

    fn section_lines(&self) -> Vec<Line> {
        let is_page = self.search.text().trim().is_empty();
        let current = is_page.then(|| self.section());
        let item = |section: Section| {
            let (label, is_chosen) = (section.title().to_owned(), current == Some(section));
            let face = Face::Item { label, colors: None, is_chosen };
            Line::Cells(vec![Cell::new(Id::Section(section), face)])
        };
        Section::ALL.map(item).into()
    }

    fn footer(&self, frame: &Frame<'_>, area: Rect) -> Placed {
        let button = |id, label| self.sure_button(id, label, text::RESET_SURE);
        let mut resets = Vec::new();
        if self.can_reset_section() {
            resets.push(button(Id::ResetSection, text::RESET_SECTION));
        }
        resets.push(button(Id::ResetAll, text::RESET_ALL));
        let mut writer = Writer { frame, area, y: area.y, elements: Vec::new(), faces: Vec::new() };
        writer.cells(area, resets);
        let width = frame.button_width(text::DONE);
        let done = Rect { x: area.right().saturating_sub(width), width, ..area };
        writer.control(done, Cell::button(Id::Done, text::DONE, ButtonLook::Primary));
        (writer.elements, writer.faces)
    }

    /// Whether a section is shown, not what a search found, and has a setting to put back.
    fn can_reset_section(&self) -> bool {
        if !self.search.text().trim().is_empty() {
            return false;
        }
        let Page::Section(section) = self.page else { return false };
        let mut groups = text::GROUPS.iter().filter(|group| group.section == section);
        let is_setting = |kind| {
            !matches!(
                kind,
                Kind::Fixed(_) | Kind::Button(_) | Kind::File(..) | Kind::Recent | Kind::Recipes
            )
        };
        section == Section::Keybindings
            || groups.any(|group| group.settings.iter().any(|s| is_setting(s.kind)))
    }
}

/// A scrolled part of the panel.
#[derive(Debug, Clone, Copy)]
enum Part {
    Sections(Rect),
    Page(Rect),
}
