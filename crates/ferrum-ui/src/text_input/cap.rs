//! How much text a text input holds: characters for names, bytes for what the project model caps
//! in bytes (icons, paths, commands).

/// How much text a [`TextInput`](super::TextInput) holds at most.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Cap {
    /// Characters (names: the model counts characters).
    Chars(usize),
    /// UTF-8 bytes (icons, paths, commands: the model counts bytes).
    Bytes(usize),
}

impl Default for Cap {
    fn default() -> Self {
        Self::Chars(0)
    }
}

impl Cap {
    /// The longest prefix of `text` that fits beside `kept` (the text that stays).
    pub(super) fn fitting<'a>(self, kept: &str, text: &'a str) -> &'a str {
        let end = match self {
            Self::Chars(max) => {
                let room = max.saturating_sub(kept.chars().count());
                text.char_indices().nth(room).map_or(text.len(), |(at, _)| at)
            }
            Self::Bytes(max) => {
                let room = max.saturating_sub(kept.len());
                let mut end = room.min(text.len());
                while !text.is_char_boundary(end) {
                    end -= 1;
                }
                end
            }
        };
        text.get(..end).unwrap_or_default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::text_input::TextInput;

    #[test]
    fn byte_caps_never_split_a_character() {
        let input = TextInput::with_cap("ééé", Cap::Bytes(5));
        assert_eq!(input.text(), "éé", "4 bytes; a third é would be 6");
        let mut icon = TextInput::with_cap("", Cap::Bytes(4));
        icon.paste("\u{1F600}x");
        assert_eq!(icon.text(), "\u{1F600}", "one 4-byte glyph fills the cap");
        assert_eq!(Cap::Chars(2).fitting("a", "bcd"), "b");
    }
}
