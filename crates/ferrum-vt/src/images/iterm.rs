//! Inline images of iTerm2 (FR-TERM-009): `OSC 1337 ; File = args : base64`, as
//! <https://iterm2.com/documentation-images.html> describes them. The subset: PNG images to show;
//! files to download (`inline=0`, the default) and other formats are ignored, and nothing is ever
//! written to a disk. An image may also come in parts, as `imgcat` sends it:
//! `MultipartFile = args`, then `FilePart = base64` for each, then `FileEnd`.

use super::in_proportion;
use super::receive::{Purpose, Transfer, TransferState};
use super::show::Spot;
use crate::core::Core;
use crate::events::EventSink;
use crate::image::{ImageSource, Packing, Picture, Request};
use crate::limits::MAX_IMAGE_SIDE;

/// Whole of a percentage.
const PERCENT: u64 = 100;

/// A width or height as the program gives it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
enum Length {
    /// The image's own, or what keeps its shape.
    #[default]
    Auto,
    Cells(u32),
    Pixels(u32),
    /// Of the screen.
    Percent(u32),
}

impl Length {
    /// `N`, `Npx`, `N%` or `auto`; anything else counts as `auto`.
    fn parse(value: &[u8]) -> Self {
        let number = |digits: &[u8]| {
            let number = std::str::from_utf8(digits).ok()?.parse().ok()?;
            (1..=MAX_IMAGE_SIDE).contains(&number).then_some(number)
        };
        let length = if let Some(digits) = value.strip_suffix(b"px") {
            number(digits).map(Self::Pixels)
        } else if let Some(digits) = value.strip_suffix(b"%") {
            number(digits).map(Self::Percent)
        } else {
            number(value).map(Self::Cells)
        };
        length.unwrap_or_default()
    }

    /// In pixels, on a screen of `cells` cells of `cell` pixels.
    fn pixels(self, cells: usize, cell: u16) -> Option<u32> {
        let cell = u64::from(cell);
        let pixels = match self {
            Self::Auto => return None,
            Self::Cells(count) => u64::from(count) * cell,
            Self::Pixels(count) => u64::from(count),
            Self::Percent(share) => {
                let screen = u64::try_from(cells).unwrap_or(u64::MAX).saturating_mul(cell);
                screen.saturating_mul(u64::from(share)) / PERCENT
            }
        };
        Some(u32::try_from(pixels).unwrap_or(MAX_IMAGE_SIDE).clamp(1, MAX_IMAGE_SIDE))
    }
}

/// Whether the image may be stretched.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
enum Aspect {
    #[default]
    Preserved,
    Free,
}

/// How an inline image is shown.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) struct InlineImage {
    width: Length,
    height: Length,
    aspect: Aspect,
}

impl InlineImage {
    /// Reads the arguments; `None` for a file that is not to be shown.
    fn parse(args: &[u8]) -> Option<Self> {
        let mut image = Self::default();
        let mut is_inline = false;
        for arg in args.split(|&byte| byte == b';') {
            let at = memchr::memchr(b'=', arg).unwrap_or(arg.len());
            let value = arg.get(at + 1..).unwrap_or_default();
            match arg.get(..at).unwrap_or_default() {
                b"inline" => is_inline = value == b"1",
                b"width" => image.width = Length::parse(value),
                b"height" => image.height = Length::parse(value),
                b"preserveAspectRatio" if value == b"0" => image.aspect = Aspect::Free,
                _ => {} // `name` and `size` are for downloads
            }
        }
        is_inline.then_some(image)
    }
}

/// `size` scaled to `width`, or to `height`, or to the largest that fits both.
fn scaled(size: (u32, u32), width: Option<u32>, height: Option<u32>) -> (u32, u32) {
    match (width, height) {
        (None, None) => size,
        (Some(width), None) => (width, in_proportion(size.1, size.0, width)),
        (None, Some(height)) => (in_proportion(size.0, size.1, height), height),
        (Some(width), Some(height)) => {
            let by_width = in_proportion(size.1, size.0, width);
            if by_width <= height {
                (width, by_width)
            } else {
                (in_proportion(size.0, size.1, height), height)
            }
        }
    }
}

impl<S: EventSink> Core<S> {
    /// OSC 1337, but for the strings that carry data. Of its many commands only the files are
    /// served.
    pub(crate) fn osc_iterm(&mut self, rest: &[u8]) {
        if let Some(args) = rest.strip_prefix(b"MultipartFile=") {
            self.inline_begins(args);
        } else if rest == b"FileEnd" && self.expects_inline_part() {
            self.inline_ends();
        }
    }

    /// An image comes, with `args`; false when it is not to be shown.
    pub(crate) fn inline_begins(&mut self, args: &[u8]) -> bool {
        let image = InlineImage::parse(args).filter(|_| self.shows_images());
        let transfer = image.map(|image| {
            Transfer::new(Purpose::Inline(image), TransferState::Good, &self.image_room)
        });
        let is_shown = transfer.is_some();
        self.image_starts();
        if !is_shown && self.images.is_none() {
            return false;
        }
        let Ok(images) = self.started_images() else {
            tracing::debug!("an inline image without room was discarded");
            return false;
        };
        images.transfer = transfer;
        is_shown
    }

    /// All of it came.
    pub(crate) fn inline_ends(&mut self) {
        self.image_string_ends();
        let Some(images) = self.images.as_deref_mut() else { return };
        if let Some(Transfer { purpose: Purpose::Inline(image), state, bytes, .. }) =
            images.transfer.take()
            && state == TransferState::Good
        {
            let source = ImageSource::Png { packing: Packing::Plain, bytes };
            self.request_image(Request::Inline(image), source);
        }
    }

    /// Whether a part of an image may come (`FilePart`).
    pub(crate) fn expects_inline_part(&self) -> bool {
        let transfer = self.images.as_deref().and_then(|images| images.transfer.as_ref());
        transfer.is_some_and(|transfer| matches!(transfer.purpose, Purpose::Inline(_)))
    }

    /// Shows an inline image: in the size asked for, else its own, not wider than the screen.
    pub(super) fn show_inline(
        &mut self,
        image: InlineImage,
        picture: Picture,
    ) -> Option<(u32, Picture)> {
        let key = self.add_image(&picture, (0, 0)).ok()?;
        let grid = &self.screen().grid;
        let (cols, lines) = (grid.cols(), grid.lines());
        let width = image.width.pixels(cols, self.cell_size.0);
        let height = image.height.pixels(lines, self.cell_size.1);
        let size = match (image.aspect, width, height) {
            (Aspect::Free, Some(width), Some(height)) => (width, height),
            _ => scaled(picture.original, width, height),
        };
        let screen = Length::Percent(100).pixels(cols, self.cell_size.0);
        let is_too_wide = width.is_none() && screen.is_some_and(|screen| size.0 > screen);
        let size = if is_too_wide { scaled(size, screen, None) } else { size };
        self.show(key, &Spot::on_cells(picture.original, size));
        Some((key, picture))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lengths_are_cells_pixels_or_a_share_of_the_screen() {
        let pixels = |value: &str| Length::parse(value.as_bytes()).pixels(80, 10);
        assert_eq!(pixels("4"), Some(40));
        assert_eq!(pixels("4px"), Some(4));
        assert_eq!(pixels("50%"), Some(400));
        assert_eq!(pixels("10000%"), Some(MAX_IMAGE_SIDE));
        for auto in ["auto", "", "0", "-1", "99999999999", "px", "%"] {
            assert_eq!(pixels(auto), None, "{auto}");
        }
    }

    #[test]
    fn only_inline_files_are_shown() {
        assert_eq!(InlineImage::parse(b"name=AAAA;size=3"), None);
        assert_eq!(InlineImage::parse(b"inline=0"), None);
        let image = InlineImage::parse(b"width=3;inline=1;preserveAspectRatio=0;height=auto");
        let expected =
            InlineImage { width: Length::Cells(3), height: Length::Auto, aspect: Aspect::Free };
        assert_eq!(image, Some(expected));
    }

    #[test]
    fn a_scaled_image_keeps_its_shape() {
        assert_eq!(scaled((20, 10), Some(40), None), (40, 20));
        assert_eq!(scaled((20, 10), None, Some(40)), (80, 40));
        assert_eq!(scaled((20, 10), Some(40), Some(10)), (20, 10));
        assert_eq!(scaled((10_000, 1), Some(1), None), (1, 1));
    }
}
