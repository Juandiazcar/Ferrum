//! The icon of `assets/brand/png` in the format of each system.

use std::path::Path;

use anyhow::{Context, Result};

use super::{arg, copy, must};

/// The pictures there are.
pub(super) const SIZES: [u32; 8] = [16, 32, 48, 64, 128, 256, 512, 1_024];

pub(super) fn png(size: u32) -> String {
    format!("assets/brand/png/ferrum-icon-{size}.png")
}

/// Writes the `.icns` of macOS to `to`, with `work` as its folder of pictures.
pub(super) fn icns(work: &Path, to: &Path) -> Result<()> {
    for points in [16, 32, 128, 256, 512] {
        copy(Path::new(&png(points)), &work.join(format!("icon_{points}x{points}.png")))?;
        let double = work.join(format!("icon_{points}x{points}@2x.png"));
        copy(Path::new(&png(points * 2)), &double)?;
    }
    must(&["iconutil", "-c", "icns", "-o", arg(to)?, arg(work)?])
}

/// Writes the `.ico` of Windows to `to`: a table and the pictures as they are.
pub(super) fn ico(to: &Path) -> Result<()> {
    let sizes = SIZES.into_iter().filter(|size| *size <= 256);
    let pictures: Vec<(u32, Vec<u8>)> =
        sizes.map(|size| Ok((size, std::fs::read(png(size))?))).collect::<Result<_>>()?;
    if let Some(parent) = to.parent() {
        std::fs::create_dir_all(parent)?;
    }
    std::fs::write(to, ico_of(&pictures)?).context("the icon could not be written")
}

/// `ICONDIR`, one `ICONDIRENTRY` a picture, the pictures.
fn ico_of(pictures: &[(u32, Vec<u8>)]) -> Result<Vec<u8>> {
    let count = u16::try_from(pictures.len())?;
    let mut bytes = [0u16, 1, count].map(u16::to_le_bytes).concat();
    let mut offset = 6 + 16 * u32::from(count);
    for (size, picture) in pictures {
        let length = u32::try_from(picture.len())?;
        // 256 is written as 0.
        let side = u8::try_from(size % 256)?;
        bytes.extend([side, side, 0, 0]);
        bytes.extend([1u16, 32].map(u16::to_le_bytes).concat());
        bytes.extend([length, offset].map(u32::to_le_bytes).concat());
        offset += length;
    }
    for (_, picture) in pictures {
        bytes.extend(picture);
    }
    Ok(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_ico_says_where_each_picture_is() {
        let bytes = ico_of(&[(16, vec![1, 2]), (256, vec![3])]).unwrap();
        assert_eq!(bytes[..6], [0, 0, 1, 0, 2, 0]);
        assert_eq!(bytes[6..22], [16, 16, 0, 0, 1, 0, 32, 0, 2, 0, 0, 0, 38, 0, 0, 0]);
        assert_eq!(bytes[22..38], [0, 0, 0, 0, 1, 0, 32, 0, 1, 0, 0, 0, 40, 0, 0, 0]);
        assert_eq!(bytes[38..], [1, 2, 3]);
    }
}
