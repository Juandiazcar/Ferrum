//! PNG files that no encoder writes: interlaced ones, and ones with chunks of nothing.

use std::io::Write as _;

use flate2::Compression;
use flate2::write::ZlibEncoder;

pub(crate) fn zlib(bytes: &[u8]) -> Vec<u8> {
    let mut out = ZlibEncoder::new(Vec::new(), Compression::best());
    out.write_all(bytes).unwrap();
    out.finish().unwrap()
}

pub(crate) fn chunk(kind: [u8; 4], content: &[u8]) -> Vec<u8> {
    let mut crc = flate2::Crc::new();
    crc.update(&kind);
    crc.update(content);
    let length = u32::try_from(content.len()).unwrap().to_be_bytes();
    [&length, &kind, content, &crc.sum().to_be_bytes()].concat()
}

/// First column, first row, and the distances to the next, of the passes of an interlaced image.
const PASSES: [[u32; 4]; 7] = [
    [0, 0, 8, 8],
    [4, 0, 8, 8],
    [0, 4, 4, 8],
    [2, 0, 4, 4],
    [0, 2, 2, 4],
    [1, 0, 2, 2],
    [0, 1, 1, 2],
];

/// The order of the rows of a file.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Order {
    TopDown,
    Interlaced,
}

/// A black file of `side` by `side` gray pixels, with `extra` before its data and in the middle.
pub(crate) fn black(side: u32, order: Order, extra: &[u8]) -> Vec<u8> {
    let sides = [side.to_be_bytes(), side.to_be_bytes()].concat();
    let header = [&sides[..], &[8, 0, 0, 0, u8::from(order == Order::Interlaced)]].concat();
    let bytes_of = |[x, y, across, down]: [u32; 4]| {
        (1 + side.saturating_sub(x).div_ceil(across)) * side.saturating_sub(y).div_ceil(down)
    };
    let bytes = if order == Order::Interlaced {
        PASSES.map(bytes_of).iter().sum()
    } else {
        side * (side + 1)
    };
    let pixels = zlib(&vec![0; bytes as usize]);
    let (first, second) = pixels.split_at(pixels.len() / 2);
    let parts: [&[u8]; 7] = [
        b"\x89PNG\r\n\x1a\n",
        &chunk(*b"IHDR", &header),
        extra,
        &chunk(*b"IDAT", first),
        extra,
        &chunk(*b"IDAT", second),
        &chunk(*b"IEND", b""),
    ];
    parts.concat()
}
