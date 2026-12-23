//! The formats of a clipboard Ferrum reads and writes, as X11 targets and Wayland MIME types name
//! them (the same names), and which one a read takes.

use super::{Content, Images};

/// A format Ferrum knows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Format {
    /// `text/plain;charset=utf-8`.
    PlainUtf8,
    /// `UTF8_STRING`, X11's UTF-8 text.
    Utf8,
    /// `text/plain` with no charset: UTF-8 in practice.
    Plain,
    /// `STRING`, X11's Latin-1 text (some owners give UTF-8).
    Latin1,
    /// `image/png`.
    Png,
}

impl Format {
    /// Every format in the order a read prefers them: text first, then an image.
    pub(super) const ALL: [Self; 5] =
        [Self::PlainUtf8, Self::Utf8, Self::Plain, Self::Latin1, Self::Png];

    /// Its X11 target and Wayland MIME type.
    pub(super) const fn name(self) -> &'static str {
        match self {
            Self::PlainUtf8 => "text/plain;charset=utf-8",
            Self::Utf8 => "UTF8_STRING",
            Self::Plain => "text/plain",
            Self::Latin1 => "STRING",
            Self::Png => "image/png",
        }
    }

    /// The format called `name` (a MIME type's case does not matter).
    pub(super) fn named(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|format| format.name().eq_ignore_ascii_case(name))
    }

    /// What `bytes` in this format hold.
    pub(super) fn content(self, bytes: Vec<u8>) -> Content {
        if self == Self::Png {
            return Content::Png(bytes);
        }
        match String::from_utf8(bytes) {
            Ok(text) => Content::Text(text),
            Err(error) if self == Self::Latin1 => {
                Content::Text(error.as_bytes().iter().copied().map(char::from).collect())
            }
            Err(_) => {
                tracing::warn!("the text on the clipboard is not UTF-8");
                Content::Failed
            }
        }
    }
}

/// A set of formats: all that is kept of what an owner offers, however long its list is.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(super) struct Formats(u8);

impl Formats {
    /// What a read may ask for.
    pub(super) fn readable(images: Images) -> Self {
        let mut all = Self::default();
        for format in Format::ALL {
            all.insert(format);
        }
        if images == Images::Refused {
            all.remove(Format::Png);
        }
        all
    }

    pub(super) fn insert(&mut self, format: Format) {
        self.0 |= 1 << format as u8;
    }

    pub(super) fn remove(&mut self, format: Format) {
        self.0 &= !(1 << format as u8);
    }

    /// The formats in both.
    pub(super) fn and(self, other: Self) -> Self {
        Self(self.0 & other.0)
    }

    /// The format a read takes.
    pub(super) fn best(self) -> Option<Format> {
        Format::ALL.into_iter().find(|format| self.0 & 1 << *format as u8 != 0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn text_is_preferred_and_images_only_when_accepted() {
        let mut offered = Formats::default();
        for name in ["TARGETS", "text/html", "image/png"] {
            if let Some(format) = Format::named(name) {
                offered.insert(format);
            }
        }
        assert_eq!(offered.and(Formats::readable(Images::Accepted)).best(), Some(Format::Png));
        assert_eq!(offered.and(Formats::readable(Images::Refused)).best(), None);
        for name in ["STRING", "text/plain;charset=UTF-8"] {
            if let Some(format) = Format::named(name) {
                offered.insert(format);
            }
        }
        assert_eq!(offered.best(), Some(Format::PlainUtf8));
        offered.remove(Format::PlainUtf8);
        assert_eq!(offered.best(), Some(Format::Latin1));
    }

    #[test]
    fn bytes_are_decoded_by_their_format() {
        assert_eq!(Format::Utf8.content("añ".into()), Content::Text("añ".into()));
        assert_eq!(Format::Utf8.content(vec![0xff]), Content::Failed);
        assert_eq!(Format::Latin1.content(vec![b'a', 0xf1]), Content::Text("añ".into()));
        assert_eq!(Format::Latin1.content("añ".into()), Content::Text("añ".into()));
        assert_eq!(Format::Png.content(vec![1]), Content::Png(vec![1]));
    }
}
