//! The fixture fonts of `fixtures/fonts`, installed in a temporary directory, as the tests' system
//! fonts (`docs/08` §7: tests never read the runner's or the user's own fonts).

use ferrum_testkit::temp::TempDir;

use crate::font::SystemFonts;

/// The fixture fonts copied into a fresh temporary directory, and their scan. The directory
/// lives as long as the returned guard.
pub(crate) fn fixture_fonts() -> (TempDir, SystemFonts) {
    let dir = TempDir::new("render-fonts").expect("temporary directory");
    let fixtures = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/fonts");
    for entry in std::fs::read_dir(&fixtures).expect("fixtures/fonts") {
        let path = entry.expect("fixture entry").path();
        if path.extension().is_some_and(|extension| extension == "ttf") {
            let name = path.file_name().expect("file name");
            std::fs::copy(&path, dir.join(name)).expect("copy a fixture font");
        }
    }
    let fonts = SystemFonts::scan_dir(dir.path());
    (dir, fonts)
}

/// `font` alone, as the system's only font.
pub(crate) fn one_font(font: &[u8]) -> (TempDir, SystemFonts) {
    let dir = TempDir::new("render-font").expect("temporary directory");
    std::fs::write(dir.join("one.ttf"), font).expect("write the font");
    let fonts = SystemFonts::scan_dir(dir.path());
    (dir, fonts)
}

/// The Greek fixture font with a color bitmap of `side` pixels for `ch`, in an `sbix` table as in
/// Apple's emoji font.
pub(crate) fn bitmap_font(ch: char, side: u16) -> (TempDir, SystemFonts) {
    let font = include_bytes!("../../../fixtures/fonts/FerrumTestGreek.ttf");
    let glyph = swash::FontRef::from_index(font, 0).expect("a font").charmap().map(ch);
    let mut png = Vec::new();
    let mut encoder = png::Encoder::new(&mut png, u32::from(side), u32::from(side));
    encoder.set_color(png::ColorType::Rgba);
    let pixels: Vec<u8> = (0..u32::from(side) * u32::from(side))
        .flat_map(|at| [at.to_be_bytes()[3], at.to_be_bytes()[2], 90, 255])
        .collect();
    let mut writer = encoder.write_header().expect("png header");
    writer.write_image_data(&pixels).expect("png pixels");
    writer.finish().expect("png end");
    // One strike, whose glyphs are empty but for `glyph`.
    let glyphs = 1024;
    let start = 4 + (glyphs + 1) * 4;
    let end = start + 8 + u32::try_from(png.len()).expect("small");
    let mut sbix = vec![0, 1, 0, 1, 0, 0, 0, 1, 0, 0, 0, 12];
    sbix.extend(side.to_be_bytes());
    sbix.extend([0, 72]);
    for index in 0..=glyphs {
        sbix.extend(if index <= u32::from(glyph) { start } else { end }.to_be_bytes());
    }
    sbix.extend(b"\0\0\0\0png ");
    sbix.extend(png);
    one_font(&with_table(font, *b"sbix", &sbix))
}

/// `font` with one more table: its records are 16 bytes each and sorted by name, after a header of
/// 12 bytes.
fn with_table(font: &[u8], tag: [u8; 4], table: &[u8]) -> Vec<u8> {
    let number = |at: usize| u32::from_be_bytes(font[at..at + 4].try_into().expect("four bytes"));
    let count = usize::from(u16::from_be_bytes([font[4], font[5]]));
    let mut records: Vec<([u8; 4], [u32; 3])> = (0..count)
        .map(|index| 12 + index * 16)
        .map(|at| {
            let name = font[at..at + 4].try_into().expect("four bytes");
            (name, [number(at + 4), number(at + 8) + 16, number(at + 12)])
        })
        .collect();
    let size = |bytes: &[u8]| u32::try_from(bytes.len()).expect("small");
    records.push((tag, [0, size(font) + 16, size(table)]));
    records.sort_unstable();
    let mut out = font[..4].to_vec();
    out.extend(u16::try_from(count + 1).expect("few tables").to_be_bytes());
    out.extend(&font[6..12]);
    for (name, fields) in records {
        out.extend(name);
        out.extend(fields.map(u32::to_be_bytes).concat());
    }
    out.extend(&font[12 + count * 16..]);
    out.extend(table);
    out
}
