use super::*;

const PLACEMENT: ImagePlacement = ImagePlacement {
    image: 7,
    line: 100,
    col: 3,
    cols: 4,
    rows: 2,
    skip: 1,
    offset: (5, 8),
    size: (35, 50),
    cell: (10, 20),
    source: [0, 0, 70, 100],
    z: 0,
    hold: ImageHold::Line,
};

fn piece(offset: u32, bytes: &[u8]) -> Piece<'_> {
    Piece { image: 7, size: (2, 3), original: (70, 100), offset, bytes }
}

fn placed() -> Images {
    let mut images = Images::default();
    images.place(1, &[PLACEMENT]);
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
    let rows = ImageRows { inner: &Blank, images, first: Some((numbering, 99)), cell: (20, 40) };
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
    assert_eq!((images.wanted(), images.bytes()), (Some((7, 16)), 24));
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
        assert_eq!((images.wanted(), images.bytes()), (None, 0));
        images.place(1, &[PLACEMENT]);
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
        assert_eq!((images.wanted(), images.bytes()), (None, 0));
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
    images.place(1, &[ImagePlacement { image: 8, ..PLACEMENT }]);
    assert_eq!((images.bytes(), images.wanted()), (0, Some((8, 0))));
    assert_eq!(images.add(piece(0, &[1; 24]), 24), Progress::Incomplete, "removed meanwhile");
    assert_eq!(images.bytes(), 0);
}
