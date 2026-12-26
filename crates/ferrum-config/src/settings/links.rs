//! Settings → Terminal: the link settings (`FR-TERM-016`, `docs/09` §8 "URL schemes allowed",
//! `docs/10` §3 item 6).

use serde::{Deserialize, Serialize};

use crate::fields::read_fields;

/// URL schemes that open on Ctrl/Cmd+click by default (`docs/10` §3 item 6).
pub const DEFAULT_URL_SCHEMES: [&str; 4] = ["http", "https", "mailto", "file"];

/// Most schemes in [`UrlSchemes`] and most characters in a scheme or in a [`LinkChars`]. Reason:
/// a hard bound on a hand-edited list; real schemes are a few letters long.
pub const MAX_LINK_ITEMS: usize = 32;

/// The URL schemes allowed to open (`docs/09` §8 "URL schemes allowed", `docs/10` §3 item 6):
/// each a scheme as RFC 3986 writes it (a letter, then letters, digits, `+`, `-` or `.`),
/// compared without case; at most [`MAX_LINK_ITEMS`] of at most as many characters. A `file`
/// URL opens only when it names a file of this machine, whatever the list says. Default
/// [`DEFAULT_URL_SCHEMES`]: `ssh` and custom schemes are off (`docs/10` §3 item 6).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "Vec<String>", into = "Vec<String>")]
pub struct UrlSchemes(Vec<String>);

impl UrlSchemes {
    /// The schemes.
    pub fn get(&self) -> &[String] {
        &self.0
    }
}

impl Default for UrlSchemes {
    fn default() -> Self {
        Self(DEFAULT_URL_SCHEMES.map(str::to_owned).to_vec())
    }
}

impl TryFrom<Vec<String>> for UrlSchemes {
    type Error = String;

    fn try_from(schemes: Vec<String>) -> Result<Self, Self::Error> {
        let is_scheme = |scheme: &String| {
            let mut chars = scheme.chars();
            scheme.chars().count() <= MAX_LINK_ITEMS
                && chars.next().is_some_and(|ch| ch.is_ascii_alphabetic())
                && chars.all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '+' | '-' | '.'))
        };
        match schemes.iter().find(|scheme| !is_scheme(scheme)) {
            _ if schemes.len() > MAX_LINK_ITEMS => {
                Err(format!("at most {MAX_LINK_ITEMS} URL schemes"))
            }
            Some(bad) => Err(format!("{bad:?} is not a URL scheme")),
            None => Ok(Self(schemes)),
        }
    }
}

impl From<UrlSchemes> for Vec<String> {
    fn from(schemes: UrlSchemes) -> Self {
        schemes.0
    }
}

/// A set of punctuation characters for link detection: at most [`MAX_LINK_ITEMS`], none a letter,
/// digit, space or control character (those would split or join ordinary words).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct LinkChars(String);

impl LinkChars {
    /// The characters.
    pub fn get(&self) -> &str {
        &self.0
    }

    fn of(chars: &str) -> Self {
        Self(chars.to_owned())
    }
}

impl TryFrom<String> for LinkChars {
    type Error = String;

    fn try_from(chars: String) -> Result<Self, Self::Error> {
        let bad = |ch: char| ch.is_alphanumeric() || ch.is_whitespace() || ch.is_control();
        if chars.chars().count() > MAX_LINK_ITEMS || chars.chars().any(bad) {
            Err(format!("{chars:?}: at most {MAX_LINK_ITEMS} punctuation characters"))
        } else {
            Ok(Self(chars))
        }
    }
}

impl From<LinkChars> for String {
    fn from(chars: LinkChars) -> Self {
        chars.0
    }
}

/// How a URL or `path:line[:col]` is cut out of the text under the pointer (`FR-TERM-016`;
/// the spec does not fix these sets, `docs/14` Q-30). Whitespace always ends a word.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[non_exhaustive]
pub struct LinkCharacters {
    /// Characters that end the word a link is looked for in. Default ``"'<>`|``: the quotes and
    /// brackets shells and prose put around a URL, and the pipe.
    pub delimiters: LinkChars,
    /// Characters trimmed from the end of the word. Default `.,;:!?)]}`: sentence punctuation
    /// and closing brackets after a link. A `)`, `]` or `}` whose opener is inside the word stays:
    /// it belongs to the link (`https://x.test/a_(b)`).
    pub trailing: LinkChars,
    /// Characters trimmed from the start of the word. Default `([{`: opening brackets.
    pub leading: LinkChars,
}

read_fields!(LinkCharacters { delimiters, trailing, leading });

impl Default for LinkCharacters {
    fn default() -> Self {
        Self {
            delimiters: LinkChars::of("\"'<>`|"),
            trailing: LinkChars::of(".,;:!?)]}"),
            leading: LinkChars::of("([{"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn schemes(list: &[&str]) -> Result<UrlSchemes, String> {
        UrlSchemes::try_from(list.iter().map(|s| (*s).to_owned()).collect::<Vec<_>>())
    }

    #[test]
    fn url_schemes_default_to_the_safe_four_and_are_validated() {
        assert_eq!(UrlSchemes::default().get(), DEFAULT_URL_SCHEMES);
        assert!(schemes(&["ssh", "vscode", "x-y+z.1"]).is_ok());
        assert!(schemes(&[]).is_ok(), "nothing opens");
        for bad in ["", "1http", "ht tp", "http:", "é"] {
            assert!(schemes(&[bad]).is_err(), "{bad:?}");
        }
        assert!(schemes(&["a"; MAX_LINK_ITEMS + 1]).is_err());
        assert!(schemes(&[&"a".repeat(MAX_LINK_ITEMS + 1)]).is_err());
    }

    #[test]
    fn link_characters_are_punctuation_only() {
        let parsed: LinkCharacters = toml::from_str("trailing = \".,\"").unwrap();
        assert_eq!(parsed.trailing.get(), ".,");
        assert_eq!(parsed.leading, LinkCharacters::default().leading);
        for bad in ["a", "1", " ", "\t", "\u{a0}"] {
            assert!(LinkChars::try_from(bad.to_owned()).is_err(), "{bad:?}");
        }
        assert!(LinkChars::try_from(".".repeat(MAX_LINK_ITEMS + 1)).is_err());
    }
}
