//! Ligatures on the grid, with the embedded font, whose `->` and `!=` are ligatures.

use super::super::tests::{Screen, text};
use super::super::{Cursor, CursorShape, Overlay, Selection, SelectionKind};
use super::*;
use crate::color::Rgb;
use crate::font::{EMBEDDED_FAMILY, Family, FontSpec, Fonts};

const COLS: u16 = 12;

/// `line` painted with ligatures for the fonts `families`.
fn painted(line: &str, families: &[&str], overlay: Overlay) -> Screen {
    let mut screen = Screen::new(u16::try_from(line.len()).unwrap().max(COLS), 1);
    let families: Vec<String> = families.iter().map(|name| (*name).to_owned()).collect();
    screen.glyphs.set_ligatures(&families);
    let cells = text(line);
    screen.paint(&[Row { cells: &cells, clusters: "" }], overlay, 0);
    screen
}

/// The columns of `line` that ligatures draw otherwise.
fn changed(line: &str, overlay: Overlay) -> Vec<u16> {
    let (on, off) = (painted(line, &[EMBEDDED_FAMILY], overlay), painted(line, &[], overlay));
    let cols = u16::try_from(line.len()).unwrap();
    (0..cols).filter(|col| on.cell_pixels(*col, 0) != off.cell_pixels(*col, 0)).collect()
}

#[test]
fn a_ligature_takes_the_cells_of_its_characters_only() {
    assert_eq!(changed("a -> b != c", Overlay::default()), [2, 3, 7, 8]);
    assert_eq!(changed("plain text", Overlay::default()), [0_u16; 0]);
}

/// `FR-TERM-019`: "off by default, toggle per font".
#[test]
fn only_the_fonts_that_were_chosen_have_ligatures() {
    let plain = painted("a -> b", &[], Overlay::default());
    let other = painted("a -> b", &["Fira Code"], Overlay::default());
    assert_eq!(plain.pixels, other.pixels, "another font was chosen");
    assert_eq!(other.glyphs.cache_bytes(), plain.glyphs.cache_bytes(), "no table is made");
    let chosen = painted("a -> b", &["fira code", "jetbrains mono"], Overlay::default());
    assert_ne!(plain.pixels, chosen.pixels);
}

#[test]
fn the_cell_of_the_cursor_shows_its_own_character() {
    for shape in [CursorShape::Block, CursorShape::Bar, CursorShape::Underline, CursorShape::Hollow]
    {
        for col in [2, 3] {
            let cursor =
                Cursor { col, row: 0, shape, color: Rgb::new(9, 9, 9), text_color: Rgb::BLACK };
            let overlay = Overlay { cursor: Some(cursor), selection: None };
            assert_eq!(changed("a -> b != c", overlay), [7, 8], "{shape:?} in column {col}");
        }
    }
}

#[test]
fn a_selection_that_ends_inside_shows_the_characters() {
    let selection = |from, to| {
        let (kind, bg) = (SelectionKind::Linear, Rgb::new(90, 90, 90));
        let selection = Selection { start: (from, 0), end: (to, 0), kind, bg, fg: None };
        Overlay { cursor: None, selection: Some(selection) }
    };
    assert_eq!(changed("a -> b", selection(0, 2)), [0_u16; 0]);
    assert_eq!(changed("a -> b", selection(0, 5)), [2, 3], "whole, it stays one sign");
}

/// Not the `=` of `!==` and `=` cut apart, also where a long run is divided.
#[test]
fn a_long_run_is_divided_where_no_sign_is_cut() {
    let line = format!("{}!={}", "x".repeat(MAX_RUN - 1), "y".repeat(MAX_RUN));
    let at = u16::try_from(MAX_RUN - 1).unwrap();
    assert_eq!(changed(&line, Overlay::default()), [at, at + 1]);
    let signs = "=".repeat(2 * MAX_RUN + 2);
    assert_eq!(changed(&signs, Overlay::default()), [0_u16; 0], "no two of them are left over");
}

#[test]
fn a_change_repaints_what_is_there() {
    let mut screen = Screen::new(COLS, 1);
    let cells = text("a -> b");
    let rows = [Row { cells: &cells, clusters: "" }];
    screen.paint(&rows, Overlay::default(), 0);
    assert_eq!(screen.paint(&rows, Overlay::default(), 1), []);
    screen.glyphs.set_ligatures(&[EMBEDDED_FAMILY.to_owned()]);
    assert_eq!(screen.paint(&rows, Overlay::default(), 1).len(), 1);
    let fonts = Fonts::new(Family::Embedded, None).unwrap();
    screen.glyphs.set_fonts(fonts);
    screen.paint(&rows, Overlay::default(), 0);
    let on = painted("a -> b", &[EMBEDDED_FAMILY], Overlay::default());
    assert_eq!(screen.pixels, on.pixels, "the choice stays with new fonts");
}

/// A sign made for cells that touch would not meet across the space between them.
#[test]
fn spaced_cells_have_no_ligatures() {
    let mut screen = Screen::new(COLS, 1);
    let spec =
        FontSpec { size_px: 12.0, scale_factor: 1.0, line_height: 1.0, letter_spacing_px: 2.0 };
    let spaced = screen.glyphs.fonts().cell_metrics(&spec).unwrap();
    screen.glyphs.set_ligatures(&[EMBEDDED_FAMILY.to_owned()]);
    assert!(screen.glyphs.has_ligatures(&screen.grid.metrics));
    assert!(!screen.glyphs.has_ligatures(&spaced));
}
