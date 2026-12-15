//! A 24-bit uncompressed BMP of a frame (the test script's `snapshot`): a format every image
//! tool reads, written without a dependency.

/// Bytes of the BMP file header.
const FILE_HEADER: u32 = 14;
/// Bytes of the `BITMAPINFOHEADER` (its own first field).
const INFO_HEADER: u32 = 40;
/// Bytes of both headers: where the pixels start.
const HEADERS: u32 = FILE_HEADER + INFO_HEADER;
/// Colour planes: always 1 in a BMP.
const PLANES: u16 = 1;
/// Bits per pixel written.
const BITS: u16 = 24;
/// Bytes per pixel written (`BITS` / 8: blue, green, red).
const PIXEL_BYTES: u32 = 3;
/// Rows are padded to a multiple of 4 bytes.
const ROW_ALIGN: u32 = 4;
/// Pixels per metre at 96 dpi (the header's resolution fields).
const PIXELS_PER_METRE: u32 = 3_780;

/// The BMP of `width`×`height` pixels `0RGB`, top row first.
pub(crate) fn encode(width: u32, height: u32, pixels: &[u32]) -> Vec<u8> {
    let row_bytes =
        (width.saturating_mul(PIXEL_BYTES)).div_ceil(ROW_ALIGN).saturating_mul(ROW_ALIGN);
    let image = row_bytes.saturating_mul(height);
    let mut out = Vec::with_capacity(usize::try_from(HEADERS.saturating_add(image)).unwrap_or(0));
    out.extend_from_slice(b"BM");
    for value in [HEADERS.saturating_add(image), 0, HEADERS, INFO_HEADER, width, height] {
        out.extend_from_slice(&value.to_le_bytes());
    }
    out.extend_from_slice(&PLANES.to_le_bytes());
    out.extend_from_slice(&BITS.to_le_bytes());
    for value in [0, image, PIXELS_PER_METRE, PIXELS_PER_METRE, 0, 0] {
        out.extend_from_slice(&value.to_le_bytes());
    }
    let padding = row_bytes.saturating_sub(width.saturating_mul(PIXEL_BYTES));
    let (width, padding) =
        (usize::try_from(width).unwrap_or(0), usize::try_from(padding).unwrap_or(0));
    // BMP rows go bottom-up.
    for row in pixels.chunks(width.max(1)).rev() {
        for pixel in row {
            let [blue, green, red, _] = pixel.to_le_bytes();
            out.extend_from_slice(&[blue, green, red]);
        }
        out.extend(std::iter::repeat_n(0, padding));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_two_by_two_image() {
        let bmp = encode(2, 2, &[0x00FF_0000, 0x0000_FF00, 0x0000_00FF, 0x00FF_FFFF]);
        assert_eq!(&bmp[..2], b"BM");
        assert_eq!(bmp.len(), 54 + 2 * 8, "rows of 6 bytes padded to 8");
        assert_eq!(&bmp[54..57], &[0xFF, 0x00, 0x00], "bottom-left: blue, as BGR");
        assert_eq!(&bmp[62..65], &[0x00, 0x00, 0xFF], "top-left: red");
    }
}
