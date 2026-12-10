use super::*;

// Tests that build a tile through `tiny-skia` cannot run under Miri: `tiny-skia` 0.12 picks
// the stages for the last pixels of a span by comparing function pointers
// (`RasterPipelineBuilder::compile`), which Rust does not guarantee to be equal for the same
// function and which Miri makes unequal, so its 16-pixel stages run past the tile. The
// nine-slice drawing, the bounds and the blur run under Miri with tiles of plain pixels
// (`synthetic`).

/// A `side × side` tile of corners `corner` whose pixel at (x, y) is `pixel(x, y)`.
fn synthetic(side: u32, corner: u32, pixel: impl Fn(u32, u32) -> u32) -> Tile {
    let pixels = (0..side).flat_map(|y| (0..side).map(move |x| (x, y))).map(|(x, y)| pixel(x, y));
    Tile { side, corner, pixels: pixels.collect() }
}

const FILL: Rgb = Rgb::new(40, 44, 52);
const LINE: Rgb = Rgb::new(232, 89, 12);
const BG: Rgb = Rgb::new(16, 18, 20);

fn draw(tile: &Tile, width: u32, height: u32) -> Vec<u32> {
    let mut pixels = vec![BG.pixel(); usize::try_from(width * height).unwrap()];
    let mut target = Target::new(&mut pixels, width, height).unwrap();
    tile.draw(&mut target, Rect::new(0, 0, width, height));
    pixels
}

#[test]
#[cfg_attr(
    miri,
    ignore = "tiny-skia 0.12 picks its tail stages by comparing function pointers (RasterPipelineBuilder::compile), which Miri gives distinct addresses, so its 16-pixel stages panic past the tile (pipeline/mod.rs:205): a Miri limitation, not UB here; native runs on the three OS cover it"
)]
fn a_rounded_rect_tile_holds_two_corners_and_a_middle() {
    let tile = Tile::rounded_rect(&RoundedRect { radius: 6.0, fill: FILL, border: None }).unwrap();
    assert_eq!((tile.side, tile.corner), (13, 6));
    assert_eq!(tile.bytes(), 13 * 13 * 4);
}

#[test]
#[cfg_attr(
    miri,
    ignore = "tiny-skia 0.12 picks its tail stages by comparing function pointers (RasterPipelineBuilder::compile), which Miri gives distinct addresses, so its 16-pixel stages panic past the tile (pipeline/mod.rs:205): a Miri limitation, not UB here; native runs on the three OS cover it"
)]
fn a_stretched_rounded_rect_is_filled_inside_and_round_at_the_corners() {
    let border = Border { color: LINE, width: 1.0 };
    let tile =
        Tile::rounded_rect(&RoundedRect { radius: 6.0, fill: FILL, border: Some(border) }).unwrap();
    let (width, height) = (120, 32);
    let pixels = draw(&tile, width, height);
    let at = |x: u32, y: u32| pixels[(y * width + x) as usize];
    assert_eq!(at(60, 16), FILL.pixel(), "inside");
    assert_eq!(at(60, 0), LINE.pixel(), "the border along the edge");
    assert_eq!(at(0, 16), LINE.pixel());
    assert_eq!(at(0, 0), BG.pixel(), "outside the rounded corner");
    assert_eq!(at(width - 1, height - 1), BG.pixel());
    assert!(pixels.iter().all(|pixel| pixel >> 24 == 0));
}

#[test]
#[cfg_attr(
    miri,
    ignore = "tiny-skia 0.12 picks its tail stages by comparing function pointers (RasterPipelineBuilder::compile), which Miri gives distinct addresses, so its 16-pixel stages panic past the tile (pipeline/mod.rs:205): a Miri limitation, not UB here; native runs on the three OS cover it"
)]
fn a_rect_smaller_than_the_corners_cuts_them_at_the_middle() {
    let tile = Tile::rounded_rect(&RoundedRect { radius: 6.0, fill: FILL, border: None }).unwrap();
    let pixels = draw(&tile, 8, 8);
    assert_eq!(pixels[0], BG.pixel(), "still round");
    assert_eq!(pixels[4 * 8 + 4], FILL.pixel());
    assert_eq!(draw(&tile, 13, 13), draw(&tile, 13, 13), "deterministic");
}

#[test]
#[cfg_attr(
    miri,
    ignore = "tiny-skia 0.12 picks its tail stages by comparing function pointers (RasterPipelineBuilder::compile), which Miri gives distinct addresses, so its 16-pixel stages panic past the tile (pipeline/mod.rs:205): a Miri limitation, not UB here; native runs on the three OS cover it"
)]
fn a_shadow_fades_out_and_is_solid_under_the_shape() {
    let shadow = Shadow { radius: 6, blur: 9, color: Rgb::BLACK, alpha: 200 };
    let tile = Tile::shadow(&shadow).unwrap();
    let shape = Rect::new(20, 20, 100, 40);
    let bounds = shadow.bounds(shape, (0, 4));
    assert_eq!(bounds, Rect::new(11, 15, 118, 58));
    let (width, height) = (160, 100);
    let mut pixels = vec![0x00FF_FFFF; usize::try_from(width * height).unwrap()];
    let mut target = Target::new(&mut pixels, width, height).unwrap();
    shadow.draw(&tile, &mut target, shape, (0, 4));
    let at = |x: u32, y: u32| pixels[(y * width + x) as usize] & 0xFF;
    let solid = 255 - u32::from(scale(255, 200));
    assert_eq!(at(70, 44), solid, "under the shape the shadow is at full opacity");
    assert_eq!(at(2, 2), 255, "outside the bounds nothing");
    let fading: Vec<u32> = (bounds.x..shape.x + 4).map(|x| at(x, 44)).collect();
    assert!(fading.windows(2).all(|w| w[0] >= w[1]), "darker toward the shape: {fading:?}");
}

#[test]
fn a_shadow_past_the_top_left_edge_is_clipped_not_moved() {
    let shadow = Shadow { radius: 2, blur: 3, color: Rgb::BLACK, alpha: 200 };
    // Corners of 8 (radius + two blurs, as `Tile::shadow` makes them); every pixel distinct.
    let tile = synthetic(17, 8, |x, y| 0x8000_0000 | (y << 8) | x);
    let shape = Rect::new(1, 2, 30, 20);
    assert_eq!(shadow.bounds(shape, (0, 0)), Rect::new(0, 0, 34, 25), "2 and 1 px cut off");
    let (width, height) = (60, 50);
    let paint = |shape: Rect| {
        let mut pixels = vec![0x00FF_FFFF; usize::try_from(width * height).unwrap()];
        let mut target = Target::new(&mut pixels, width, height).unwrap();
        shadow.draw(&tile, &mut target, shape, (0, 0));
        pixels
    };
    // The same shadow 10 px further right and down, seen through the same window.
    let (near, far) = (paint(shape), paint(Rect::new(11, 12, 30, 20)));
    for y in 0..40 {
        for x in 0..50 {
            let (a, b) =
                (near[(y * width + x) as usize], far[((y + 10) * width + x + 10) as usize]);
            assert_eq!(a, b, "({x}, {y})");
        }
    }
}

#[test]
fn tiles_at_the_end_of_the_coordinate_space_draw_nothing() {
    let tile = synthetic(13, 6, |_, _| 0xFF00_0000);
    let mut pixels = vec![BG.pixel(); 64];
    let mut target = Target::new(&mut pixels, 8, 8).unwrap();
    tile.draw(&mut target, Rect::new(u32::MAX - 2, u32::MAX - 2, u32::MAX, u32::MAX));
    tile.draw(&mut target, Rect::new(0, 0, u32::MAX, 0));
    let shadow = Shadow { radius: 6, blur: 9, color: Rgb::BLACK, alpha: 200 };
    let huge = Rect::new(u32::MAX - 1, u32::MAX - 1, u32::MAX, u32::MAX);
    shadow.draw(&tile, &mut target, huge, (i32::MAX, i32::MIN));
    assert!(pixels.iter().all(|&pixel| pixel == BG.pixel()));
    assert_eq!(shadow.bounds(huge, (i32::MAX, 0)).x, u32::MAX);
}

#[test]
fn nine_slicing_keeps_the_corners_and_repeats_the_middle() {
    // Opaque pixels that encode their tile column and row.
    let tile = synthetic(5, 2, |x, y| 0xFF00_0000 | (y << 8) | x);
    let (width, height) = (9, 7);
    let mut pixels = vec![0; usize::try_from(width * height).unwrap()];
    let mut target = Target::new(&mut pixels, width, height).unwrap();
    tile.draw(&mut target, Rect::new(0, 0, width, height));
    let source = |pixel: u32| (pixel & 0xFF, (pixel >> 8) & 0xFF);
    let columns: Vec<u32> = (0..width).map(|x| source(pixels[x as usize]).0).collect();
    assert_eq!(columns, [0, 1, 2, 2, 2, 2, 2, 3, 4]);
    let rows: Vec<u32> = (0..height).map(|y| source(pixels[(y * width) as usize]).1).collect();
    assert_eq!(rows, [0, 1, 2, 2, 2, 3, 4]);
}

#[test]
fn unusable_sizes_are_refused() {
    let bad = |radius: f32| Tile::rounded_rect(&RoundedRect { radius, fill: FILL, border: None });
    assert_eq!(bad(-1.0).err(), Some(RenderError::InvalidTileSize));
    assert_eq!(bad(f32::NAN).err(), Some(RenderError::InvalidTileSize));
    assert_eq!(bad(600.0).err(), Some(RenderError::InvalidTileSize));
    let shadow = Shadow { radius: 6, blur: 300, color: Rgb::BLACK, alpha: 255 };
    assert_eq!(Tile::shadow(&shadow).err(), Some(RenderError::InvalidTileSize));
}

#[test]
#[cfg_attr(
    miri,
    ignore = "tiny-skia 0.12 picks its tail stages by comparing function pointers (RasterPipelineBuilder::compile), which Miri gives distinct addresses, so its 16-pixel stages panic past the tile (pipeline/mod.rs:205): a Miri limitation, not UB here; native runs on the three OS cover it"
)]
fn a_zero_radius_makes_a_square_tile() {
    let square = Tile::rounded_rect(&RoundedRect { radius: 0.0, fill: FILL, border: None });
    assert!(square.is_ok());
}
