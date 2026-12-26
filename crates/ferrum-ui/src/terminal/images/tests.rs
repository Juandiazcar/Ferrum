use super::*;

const PLACEMENT: ImagePlacement = ImagePlacement {
    image: 7,
    line: 100,
    col: 3,
    cols: 4,
    rows: 2,
    skip: (0, 1),
    offset: (5, 8),
    size: (35, 50),
    cell: (10, 20),
    source: [0, 0, 70, 100],
    z: 0,
    hold: ImageHold::Line,
};

const COLS: u16 = 12;

fn piece(offset: u32, bytes: &[u8]) -> Piece<'_> {
    Piece { image: 7, size: (2, 3), original: (70, 100), offset, bytes }
}

fn placed() -> Images {
    let mut images = Images::default();
    images.place(1, &[PLACEMENT], usize::MAX);
    images
}

struct Blank;

impl Rows for Blank {
    fn row(&self, _y: u16) -> Option<Row<'_>> {
        None
    }
}

/// The strips on row `y` of a view that starts at line 99 of numbering `numbering`.
fn strips(images: &Images, numbering: u32, y: u16) -> Vec<ImageStrip> {
    let mut strips = Vec::new();
    let rows = ImageRows {
        inner: &Blank,
        images,
        first: Some((numbering, 99)),
        cell: (20, 40),
        cols: COLS,
        fade: None,
    };
    rows.images(y, &mut |strip, picture| {
        assert_eq!(picture.size, (2, 3));
        strips.push(*strip);
    });
    strips
}

#[test]
fn pixels_come_in_pieces_and_show_once_complete() {
    let mut images = placed();
    assert_eq!(images.wanted(), Some((7, 0)));
    assert_eq!(images.add(piece(0, &[1; 16]), 24), Progress::Incomplete);
    assert_eq!((images.wanted(), images.pixels()), (Some((7, 16)), 24));
    assert_eq!(strips(&images, 1, 1), []);
    assert_eq!(images.add(piece(16, &[1; 8]), 0), Progress::Complete);
    assert_eq!(images.wanted(), None);
    assert_eq!(strips(&images, 1, 1).len(), 1);
    assert_eq!(strips(&images, 2, 1), [], "other line numbers");
}

#[test]
fn a_strip_scales_with_the_cells_and_starts_at_the_cut() {
    let mut images = placed();
    assert_eq!(images.add(piece(0, &[1; 24]), 24), Progress::Complete);
    assert_eq!((strips(&images, 1, 0), strips(&images, 1, 3)), (vec![], vec![]));
    let [strip] = strips(&images, 1, 2)[..] else { panic!("one strip") };
    // Cells are twice as large as when it was placed; the row is the third of the image.
    assert_eq!((strip.left, strip.top, strip.size), (3 * 20 + 10, 2 * 40 - 16, (70, 100)));
    assert_eq!((strip.columns, strip.layer), ((3, 7), ImageLayer::OverText));
    let layer = |z, hold| strip_of(ImagePlacement { z, hold, ..PLACEMENT }).layer;
    assert_eq!(layer(-1, ImageHold::Line), ImageLayer::UnderText);
    assert_eq!(layer(i32::MIN / 2, ImageHold::Line), ImageLayer::UnderText);
    assert_eq!(layer(i32::MIN / 2 - 1, ImageHold::Line), ImageLayer::Backdrop);
    assert_eq!(layer(0, ImageHold::Cells), ImageLayer::ImageCells);
}

fn strip_of(placement: ImagePlacement) -> ImageStrip {
    strip(&placement, 0, (10, 20))
}

#[test]
fn an_image_without_room_or_pixels_is_not_shown_until_the_placements_change() {
    let gone = Piece { size: (0, 0), ..piece(0, &[]) };
    let huge = Piece { size: (u32::MAX, u32::MAX), ..piece(0, &[1; 16]) };
    for (refused, room) in [(piece(0, &[1; 16]), 23), (gone, 24), (huge, usize::MAX)] {
        let mut images = placed();
        assert_eq!(images.add(refused, room), Progress::Incomplete);
        assert_eq!((images.wanted(), images.pixels()), (None, 0));
        images.place(1, &[PLACEMENT], usize::MAX);
        assert_eq!(images.wanted(), Some((7, 0)), "asked again");
    }
}

#[test]
fn pieces_that_do_not_fit_together_end_the_image() {
    let other_size = Piece { size: (3, 3), ..piece(16, &[1; 8]) };
    for wrong in [piece(8, &[1; 8]), piece(16, &[]), other_size] {
        let mut images = placed();
        let _first = images.add(piece(0, &[1; 16]), 24);
        assert_eq!(images.add(wrong, 24), Progress::Incomplete);
        assert_eq!((images.wanted(), images.pixels()), (None, 0));
    }
    let mut images = placed();
    assert_eq!(images.add(piece(8, &[1; 8]), 24), Progress::Incomplete, "never begun");
    assert_eq!(images.add(piece(0, &[1; 99]), 24), Progress::Complete, "cut to its size");
    assert_eq!(images.held.first().map(|held| held.pixels.len()), Some(24));
}

#[test]
fn pixels_go_with_the_last_placement() {
    let mut images = placed();
    let _all = images.add(piece(0, &[1; 24]), 24);
    images.place(1, &[ImagePlacement { image: 8, ..PLACEMENT }], usize::MAX);
    assert_eq!((images.pixels(), images.wanted()), (0, Some((8, 0))));
    assert_eq!(images.add(piece(0, &[1; 24]), 24), Progress::Incomplete, "removed meanwhile");
    assert_eq!(images.pixels(), 0);
}

/// Places and records take from the same room as pixels, which go first; what does not fit even so
/// is not shown.
#[test]
fn places_have_the_room_before_pixels_and_never_more_than_it() {
    let placements = |count: u32| -> Vec<ImagePlacement> {
        (0..count).map(|image| ImagePlacement { image, ..PLACEMENT }).collect()
    };
    let one = PLACE + RECORD;
    let mut images = Images::default();
    images.place(1, &placements(2), 2 * one + 48);
    assert_eq!(images.bytes(), 2 * one);
    for image in [0, 1] {
        let whole = Piece { image, ..piece(0, &[1; 24]) };
        assert_eq!(images.add(whole, 2 * one + 48 - images.bytes()), Progress::Complete);
    }
    assert_eq!(images.bytes(), 2 * one + 48);
    images.place(1, &placements(2), 2 * one + 48);
    assert_eq!(images.pixels(), 48, "the same images: nothing moves");
    // One more place in the same room, while the records move: the lower picture goes.
    images.place(1, &placements(3), 3 * one + 2 * RECORD + 24);
    assert_eq!((images.bytes(), images.pixels()), (3 * one + 24, 24));
    assert!(images.held(1).is_some() && images.held(0).is_none());
    for (count, room) in [(1_024, 300 * one), (1_024, 10 * one), (9, one - 1), (0, 0)] {
        images.place(1, &placements(count), room);
        assert!(images.bytes() <= room, "{} in {room}", images.bytes());
        let most = u32::try_from(room / one).unwrap().min(count);
        assert!(images.placements.len() >= most as usize, "{} shown", images.placements.len());
        let top = images.placements.last().map(|placement| placement.image);
        assert_eq!(top, count.checked_sub(1).filter(|_| !images.placements.is_empty()), "the top");
    }
    assert_eq!(images.bytes(), 0);
}

/// First column, number of columns and transparency of an image.
type Place = (u16, u16, u8);

/// Images of one line, from the bottom up.
fn stacked(places: &[Place]) -> Images {
    let mut images = Images::default();
    let place = |(image, &(col, cols, _)): (u32, &Place)| ImagePlacement {
        image,
        col,
        cols,
        rows: 1,
        skip: (0, 0),
        offset: (0, 0),
        size: (u32::from(cols) * 10, 20),
        ..PLACEMENT
    };
    let placements: Vec<_> = (0..).zip(places).map(place).collect();
    images.place(1, &placements, usize::MAX);
    for (image, &(_, _, alpha)) in (0..).zip(places) {
        let bytes = &[0, 0, 0, alpha];
        let piece = Piece { image, size: (1, 1), original: (1, 1), offset: 0, bytes };
        assert_eq!(images.add(piece, usize::MAX), Progress::Complete);
    }
    images
}

/// The images drawn on the line of [`stacked`].
fn drawn(images: &Images) -> Vec<u32> {
    let mut drawn = Vec::new();
    let rows = ImageRows {
        inner: &Blank,
        images,
        first: Some((1, 100)),
        cell: (10, 20),
        cols: COLS,
        fade: None,
    };
    rows.images(0, &mut |strip, _| drawn.push(strip.image));
    drawn
}

#[test]
fn a_row_is_covered_a_bounded_number_of_times() {
    let whole = (0, COLS, 9);
    let hidden = if cfg!(miri) { 16 } else { 1_096 }; // eight minutes under Miri, the same code
    let top: Vec<_> = (0..).skip(hidden).take(4).collect();
    assert_eq!(drawn(&stacked(&vec![whole; hidden + 4])), top, "the top ones");
    let third = |at: u16| (at % 3 * 4, 4, 9);
    let mosaic: Vec<_> = (0..12).map(third).collect();
    assert_eq!(drawn(&stacked(&mosaic)).len(), 12, "as much as four whole ones");
    let beyond = (0, u16::MAX, 9);
    assert_eq!(drawn(&stacked(&[beyond; 9])).len(), 4, "the columns on the screen count");
}

#[test]
fn an_opaque_image_hides_what_is_below_it() {
    let (whole, narrow) = ((0, COLS, 255), (2, 3, 9));
    let all = [whole, narrow, whole, narrow];
    assert_eq!(drawn(&stacked(&all)), [2, 3]);
    assert_eq!(drawn(&stacked(&[whole, (2, 3, 255)])), [0, 1], "not all of it");
    // One that hangs on cells shows on some of them only.
    let mut images = stacked(&[whole, whole]);
    images.placements[1].hold = ImageHold::Cells;
    assert_eq!(drawn(&images), [0, 1]);
}

#[test]
fn an_opaque_image_hides_the_cells_it_fills_only() {
    let shown = |change: fn(&mut ImagePlacement)| {
        let mut images = stacked(&[(6, 6, 9), (0, COLS, 255)]);
        change(&mut images.placements[1]);
        drawn(&images)
    };
    assert_eq!(shown(|_| {}), [1]);
    assert_eq!(shown(|top| top.size.0 = 119), [0, 1], "its last cell is not full");
    assert_eq!(shown(|top| top.size.1 = 19), [0, 1], "nor is its row");
    assert_eq!(shown(|top| top.offset.1 = 1), [0, 1]);
}

#[test]
fn a_part_of_an_image_starts_left_of_its_columns() {
    let strip = strip_of(ImagePlacement { skip: (5, 1), ..PLACEMENT });
    assert_eq!((strip.left, strip.top, strip.columns), (-2 * 10 + 5, 20 - 8, (3, 7)));
}
