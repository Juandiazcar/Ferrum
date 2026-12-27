use super::*;
use crate::color::Rgb;
use crate::font::{Family, FontSpec, Fonts};
use crate::glyph::Glyphs;
use crate::paint::{CellText, Cursor, CursorShape, Frame, Grid, Overlay, Painter, Row, Rows};
use crate::target::Target;

const BG: Rgb = Rgb::new(16, 18, 20);
const RED: [u8; 4] = [255, 0, 0, 255];
const BLUE: [u8; 4] = [0, 0, 255, 255];

/// Rows of blank cells and one image over the first of them.
struct Shown {
    cells: Vec<Cell>,
    strip: ImageStrip,
    pixels: Vec<u8>,
    size: (u32, u32),
    original: (u32, u32),
    fade: Option<Fade>,
}

impl Shown {
    /// An image of 4 by 2 pixels, red on the left and blue on the right, on the first of 4 cells.
    fn new(layer: ImageLayer) -> Self {
        let row = [RED, RED, BLUE, BLUE].concat();
        let strip = ImageStrip {
            image: 1,
            left: 0,
            top: 0,
            size: (4, 2),
            source: [0, 0, 4, 2],
            columns: (0, 4),
            layer,
        };
        let cells = vec![Cell::blank(Rgb::new(200, 200, 200), BG); 4];
        Self { cells, strip, pixels: row.repeat(2), size: (4, 2), original: (4, 2), fade: None }
    }
}

impl Rows for Shown {
    fn row(&self, y: u16) -> Option<Row<'_>> {
        (y == 0).then_some(Row { cells: &self.cells, clusters: "" })
    }

    fn images(&self, y: u16, draw: &mut dyn FnMut(&ImageStrip, Picture<'_>)) {
        if y == 0 {
            let (size, original) = (self.size, self.original);
            draw(&self.strip, Picture { pixels: &self.pixels, size, original, fade: self.fade });
        }
    }
}

/// Paints one frame of 4 by 1 cells and returns the colors of its pixel lines.
struct Screen {
    glyphs: Glyphs,
    painter: Painter,
    grid: Grid,
    pixels: Vec<u32>,
}

impl Screen {
    fn new() -> Self {
        let fonts = Fonts::new(Family::Embedded, None).unwrap();
        let spec =
            FontSpec { size_px: 12.0, scale_factor: 1.0, line_height: 1.0, letter_spacing_px: 0.0 };
        let metrics = fonts.cell_metrics(&spec).unwrap();
        let pane = Rect::new(0, 0, metrics.width * 4, metrics.height * 2);
        let grid = Grid { pane, x: 0, y: 0, cols: 4, rows: 2, metrics, background: BG };
        let pixels = vec![0; usize::try_from(pane.width * pane.height).unwrap()];
        Self { glyphs: Glyphs::new(fonts, 1 << 20), painter: Painter::new(), grid, pixels }
    }

    fn paint(&mut self, rows: &Shown, overlay: Overlay, age: u8) -> usize {
        let pane = self.grid.pane;
        let mut target = Target::new(&mut self.pixels, pane.width, pane.height).unwrap();
        let frame =
            Frame { grid: self.grid, rows, overlay, buffer_age: age, covered: Rect::default() };
        self.painter.paint(&mut self.glyphs, &mut target, &frame).len()
    }

    fn at(&self, x: u32, y: u32) -> Rgb {
        let at = usize::try_from(y * self.grid.pane.width + x).unwrap();
        self.pixels.get(at).map_or(Rgb::BLACK, |&pixel| Rgb::from_pixel(pixel))
    }

    /// The first `count` pixels of line `y`.
    fn line(&self, y: u32, count: u32) -> Vec<Rgb> {
        (0..count).map(|x| self.at(x, y)).collect()
    }
}

fn rgb([red, green, blue, _]: [u8; 4]) -> Rgb {
    Rgb::new(red, green, blue)
}

#[test]
fn an_image_is_drawn_pixel_by_pixel_at_its_own_size() {
    let mut screen = Screen::new();
    let mut shown = Shown::new(ImageLayer::OverText);
    let _damage = screen.paint(&shown, Overlay::default(), 0);
    let row = [rgb(RED), rgb(RED), rgb(BLUE), rgb(BLUE), BG];
    assert_eq!([screen.line(0, 5), screen.line(1, 5)], [row, row]);
    assert_eq!(screen.line(2, 5), [BG; 5], "below the image");
    // Cut on the left and the top, as by the edge of the screen.
    (shown.strip.left, shown.strip.top) = (-1, 1);
    let _damage = screen.paint(&shown, Overlay::default(), 0);
    assert_eq!(screen.line(0, 4), [rgb(RED), rgb(BLUE), rgb(BLUE), BG]);
    assert_eq!(screen.line(1, 4), [BG; 4]);
}

/// A presenter that renews its surface (X11 does every few thousand frames) hands over a buffer of
/// age 0: an unchanged image is drawn again too.
#[test]
fn a_new_buffer_gets_the_image_again() {
    let mut screen = Screen::new();
    let shown = Shown::new(ImageLayer::UnderText);
    let _first = screen.paint(&shown, Overlay::default(), 0);
    let before = screen.pixels.clone();
    assert_eq!(screen.paint(&shown, Overlay::default(), 1), 0, "nothing changed");
    screen.pixels.fill(0xDE_AD);
    let _full = screen.paint(&shown, Overlay::default(), 0);
    assert_eq!(screen.pixels, before);
}

#[test]
fn an_image_is_scaled_and_cut_to_its_source() {
    let mut screen = Screen::new();
    let mut shown = Shown::new(ImageLayer::OverText);
    shown.strip.size = (8, 2);
    let _damage = screen.paint(&shown, Overlay::default(), 0);
    let doubled = [[rgb(RED); 4], [rgb(BLUE); 4]].concat();
    assert_eq!(screen.line(0, 8), doubled);
    // The right half of the image, which the program sent at 400 by 200 pixels.
    shown.original = (400, 200);
    shown.strip.source = [200, 0, 200, 200];
    let _damage = screen.paint(&shown, Overlay::default(), 0);
    assert_eq!(screen.line(1, 9), [vec![rgb(BLUE); 8], vec![BG]].concat());
}

#[test]
fn transparent_pixels_show_what_is_below() {
    assert_eq!(blended([0, 0, 0, 0], 0x12_34_56), 0x12_34_56);
    assert_eq!(blended([128, 0, 0, 128], 0xFF_FF_FF), 0xFF_7F_7F);
    assert_eq!(blended([1, 2, 3, 255], 0xFF_FF_FF), 0x01_02_03);
    assert_eq!(blended([255; 4], 0), 0xFF_FF_FF);
    assert_eq!(blended([255, 255, 255, 1], 0xFF_FF_FF), 0xFF_FF_FF, "not premultiplied: no carry");
}

#[test]
fn layers_respect_backgrounds_the_cursor_and_the_marked_cells() {
    let mut screen = Screen::new();
    let other = Rgb::new(9, 9, 9);
    let width = screen.grid.metrics.width;
    let mut drawn = |layer, overlay| {
        let mut shown = Shown::new(layer);
        shown.strip.size = (width * 4, 2);
        shown.cells[1].bg = other;
        shown.cells[2].has_image = true;
        let _damage = screen.paint(&shown, overlay, 0);
        [0, 1, 2, 3].map(|col| screen.at(col * width, 0))
    };
    let (red, blue) = (rgb(RED), rgb(BLUE));
    assert_eq!(drawn(ImageLayer::Backdrop, Overlay::default()), [red, other, blue, blue]);
    assert_eq!(drawn(ImageLayer::UnderText, Overlay::default()), [red, red, blue, blue]);
    assert_eq!(drawn(ImageLayer::ImageCells, Overlay::default()), [BG, other, blue, BG]);
    let color = Rgb::new(1, 1, 1);
    let shape = CursorShape::Block;
    let cursor = Some(Cursor { col: 2, row: 0, shape, color, text_color: BG });
    let overlay = Overlay { cursor, selection: None };
    assert_eq!(drawn(ImageLayer::ImageCells, overlay), [BG, other, color, BG]);
    assert_eq!(drawn(ImageLayer::OverText, overlay), [red, red, blue, blue]);
}

#[test]
fn an_image_on_cells_covers_their_text() {
    let mut screen = Screen::new();
    let mut drawn = |layer| {
        let mut shown = Shown::new(layer);
        shown.strip.size = (screen.grid.metrics.width * 4, screen.grid.metrics.height);
        for cell in &mut shown.cells {
            (cell.text, cell.has_image) = (CellText::Char('█'), true);
        }
        shown.cells[3].has_image = false; // written over since
        let _damage = screen.paint(&shown, Overlay::default(), 0);
        [0, 1, 2, 3].map(|col| screen.at(col * screen.grid.metrics.width + 1, 1))
    };
    let (red, blue, text) = (rgb(RED), rgb(BLUE), Rgb::new(200, 200, 200));
    assert_eq!(drawn(ImageLayer::ImageCells), [red, red, blue, text]);
    assert_eq!(drawn(ImageLayer::UnderText), [text; 4]);
}

#[test]
fn a_changed_image_repaints_its_row_only() {
    let mut screen = Screen::new();
    let mut shown = Shown::new(ImageLayer::OverText);
    let _first = screen.paint(&shown, Overlay::default(), 0);
    assert_eq!(screen.paint(&shown, Overlay::default(), 1), 0);
    shown.strip.image = 2;
    assert_eq!(screen.paint(&shown, Overlay::default(), 1), 1);
}

#[test]
fn nonsense_from_the_caller_draws_nothing_and_does_not_panic() {
    let mut screen = Screen::new();
    for (left, top, side) in [
        (i64::MIN, i64::MIN, u32::MAX),
        (i64::MAX, i64::MAX, u32::MAX),
        (0, 0, 0),
        (0, 0, u32::MAX),
        (-5, -5, 3),
    ] {
        let mut shown = Shown::new(ImageLayer::OverText);
        (shown.strip.left, shown.strip.top) = (left, top);
        (shown.strip.size, shown.strip.source) = ((side, side), [side; 4]);
        (shown.size, shown.original) = ((side, 2), (side, side));
        shown.strip.columns = (3, u16::MAX);
        let _damage = screen.paint(&shown, Overlay::default(), 0);
        assert_eq!(screen.line(0, 4), [BG; 4]);
    }
}

/// Another fade is another look: the row is painted again, half of it the other color, also where
/// the image lets half of what is under it show.
#[test]
fn a_faded_image_is_mixed_with_the_other_color() {
    let mut screen = Screen::new();
    let mut shown = Shown::new(ImageLayer::OverText);
    let _damage = screen.paint(&shown, Overlay::default(), 0);
    shown.fade = Some(Fade { toward: Rgb::new(0, 100, 200), percent: 50 });
    assert_ne!(screen.paint(&shown, Overlay::default(), 1), 0, "painted again");
    let [red, blue] = [Rgb::new(128, 50, 100), Rgb::new(0, 50, 228)];
    assert_eq!(screen.line(0, 4), [red, red, blue, blue]);
    shown.pixels = [100, 0, 0, 128].repeat(8);
    let _damage = screen.paint(&shown, Overlay::default(), 0);
    let half =
        |channel: u32, under: u32| u8::try_from(channel + (under * 127 + 127) / 255).unwrap();
    assert_eq!(screen.line(0, 1), [Rgb::new(half(50, 16), half(25, 18), half(50, 20))]);
}
