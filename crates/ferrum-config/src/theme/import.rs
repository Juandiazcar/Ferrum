//! Themes of other terminals (`FR-UI-008`): Alacritty (`TOML`, and its older `YAML`), iTerm2
//! (`.itermcolors`), Windows Terminal (`JSON`), Kitty (`.conf`) and base16 (`YAML`).
//!
//! The parsers read only what theme files use, not whole languages, so none needs a dependency.
//! A theme file comes from the internet: its size ([`MAX_THEME_BYTES`]), nesting and number of
//! items are bounded, and other files it names are never read.

use super::derive::{Found, Unusable};
use super::{THEME_SCHEMA, Theme};
use crate::store;
use crate::value::Rgb;

mod alacritty;
mod base16;
mod iterm;
mod json;
mod kitty;
mod windows_terminal;
mod yaml;

/// Largest theme file read: 256 KiB. Reason: theme files are 1 to 20 KiB, and a Windows Terminal
/// `settings.json` full of color schemes stays below 100 KiB.
pub const MAX_THEME_BYTES: usize = 256 * 1_024;

/// Most themes taken from one file (a Windows Terminal `settings.json` holds several). Reason:
/// the settings ship ten; 64 leaves room and bounds what one import adds to the list.
pub const MAX_THEMES_PER_FILE: usize = 64;

/// Longest theme name kept, in characters: what fits a row of the theme list.
const MAX_THEME_NAME_CHARS: usize = 48;

/// Why a file is not imported.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
pub enum ThemeImportError {
    /// The file name does not end in one of the known extensions.
    #[error("not a theme file of a known terminal")]
    Unsupported,
    /// Above [`MAX_THEME_BYTES`].
    #[error("larger than {MAX_THEME_BYTES} bytes")]
    TooLarge,
    /// The file is not written the way its extension says.
    #[error("not valid for its format")]
    Syntax,
    /// A foreground, a background or one of the 8 normal colors is missing.
    #[error("it has no complete set of colors")]
    MissingColors,
    /// `docs/00` §5: dark themes only.
    #[error("a light theme")]
    Light,
}

impl From<Unusable> for ThemeImportError {
    fn from(reason: Unusable) -> Self {
        match reason {
            Unusable::Missing => Self::MissingColors,
            Unusable::Light => Self::Light,
        }
    }
}

/// One theme's colors with the name and author the file gives.
#[derive(Debug, Default)]
struct Named {
    name: Option<String>,
    author: Option<String>,
    found: Found,
}

/// The themes in `bytes`, the content of a file called `file_name`; its extension says the
/// format. A Ferrum theme (`docs/09` §9) is taken as it is.
///
/// # Errors
/// [`ThemeImportError`]. Of a file with several themes the usable ones are returned.
pub fn import_themes(file_name: &str, bytes: &[u8]) -> Result<Vec<Theme>, ThemeImportError> {
    if bytes.len() > MAX_THEME_BYTES {
        return Err(ThemeImportError::TooLarge);
    }
    let text = std::str::from_utf8(bytes).map_err(|_| ThemeImportError::Syntax)?;
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let (stem, extension) = file_name.rsplit_once('.').ok_or(ThemeImportError::Unsupported)?;
    let named = match extension.to_ascii_lowercase().as_str() {
        "toml" => {
            if let Some(theme) = own(text, stem)? {
                return Ok(vec![theme]);
            }
            vec![alacritty::from_toml(text)?]
        }
        "yml" | "yaml" => {
            let yaml = yaml::parse(text)?;
            vec![base16::from_yaml(&yaml).unwrap_or_else(|| alacritty::from_yaml(&yaml))]
        }
        "itermcolors" => vec![iterm::parse(text)?],
        "json" | "jsonc" => windows_terminal::parse(text)?,
        "conf" => vec![kitty::parse(text)],
        _ => return Err(ThemeImportError::Unsupported),
    };
    build(named, stem)
}

/// The Ferrum theme in `text`, or `None` when it is a file of another program.
fn own(text: &str, stem: &str) -> Result<Option<Theme>, ThemeImportError> {
    let table: toml::Table = text.parse().map_err(|_| ThemeImportError::Syntax)?;
    let variant = table.get("meta").and_then(|meta| meta.get("variant"));
    if variant.and_then(toml::Value::as_str) == Some("light") {
        return Err(ThemeImportError::Light); // the model knows no such variant
    }
    let Ok((mut theme, _)) = store::parse::<Theme>(text, &THEME_SCHEMA) else { return Ok(None) };
    if theme.is_light() {
        return Err(ThemeImportError::Light);
    }
    theme.meta.name = clean_name(&theme.meta.name, stem);
    Ok(Some(theme))
}

/// Extensions [`import_themes`] knows, for a file picker.
pub const THEME_EXTENSIONS: [&str; 7] =
    ["toml", "yml", "yaml", "itermcolors", "json", "jsonc", "conf"];

fn build(named: Vec<Named>, stem: &str) -> Result<Vec<Theme>, ThemeImportError> {
    let mut reason = ThemeImportError::MissingColors;
    let mut themes = Vec::new();
    for Named { name, author, found } in named.into_iter().take(MAX_THEMES_PER_FILE) {
        let name = clean_name(name.as_deref().unwrap_or(stem), stem);
        match found.theme(name, author.map(|author| clean_name(&author, ""))) {
            Ok(theme) => themes.push(theme),
            Err(error) => reason = error.into(),
        }
    }
    if themes.is_empty() { Err(reason) } else { Ok(themes) }
}

/// `name` on one line and not too long, `fallback` when nothing is left.
fn clean_name(name: &str, fallback: &str) -> String {
    let clean = |text: &str| {
        let words = text.split(|ch: char| ch.is_whitespace() || ch.is_control());
        let words: Vec<_> = words.filter(|word| !word.is_empty()).collect();
        words.join(" ").chars().take(MAX_THEME_NAME_CHARS).collect::<String>()
    };
    Some(clean(name)).filter(|name| !name.is_empty()).unwrap_or_else(|| clean(fallback))
}

/// A color as theme files write it: `#rrggbb`, `#rgb`, `0xrrggbb` or `rrggbb`.
fn color(text: &str) -> Option<Rgb> {
    let hex = text.strip_prefix('#').or_else(|| text.strip_prefix("0x")).unwrap_or(text);
    match hex.len() {
        6 => Rgb::parse(&format!("#{hex}")),
        3 => {
            let doubled: String = hex.chars().flat_map(|digit| [digit, digit]).collect();
            Rgb::parse(&format!("#{doubled}"))
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests;
