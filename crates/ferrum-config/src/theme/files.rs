//! The user's themes: one file each in the `themes` directory (`docs/02` §8).

use std::collections::{BTreeSet, HashSet};
use std::fs;
use std::path::Path;

use super::{THEME_SCHEMA, Theme};
use crate::error::ConfigError;
use crate::store;

/// Most theme files listed. Reason: the list is a page of the settings; 256 is far past what a
/// person picks from, and bounds the time and memory of a directory full of files.
pub const MAX_USER_THEMES: usize = 256;

/// What a file of an imported theme is called before its name. It keeps every theme name clear
/// of the names Windows reserves (`con`, `nul`).
const FILE_PREFIX: &str = "imported-";
/// Longest part of the theme's name in its file name.
const MAX_SLUG_CHARS: usize = 48;

/// The themes in `dir`, by name. Files that are no valid dark theme are left out; a missing directory
/// is an empty one. Of two with one name, the first file by name counts.
pub fn user_themes(dir: &Path) -> Vec<Theme> {
    let mut files = BTreeSet::new(); // not collected, which compiles a sort for the paths
    files.extend(
        fs::read_dir(dir)
            .into_iter()
            .flatten()
            .filter_map(|entry| Some(entry.ok()?.path()))
            .filter(|path| path.extension().is_some_and(|ext| ext.eq_ignore_ascii_case("toml")))
            .take(MAX_USER_THEMES),
    );
    let mut names = HashSet::new();
    let found = files
        .iter()
        .filter_map(|path| {
            let text = store::read_capped(path).ok()??;
            Some(store::parse::<Theme>(&text, &THEME_SCHEMA).ok()?.0)
        })
        .filter(|theme| !theme.is_light() && names.insert(theme.meta.name.clone()));
    // Each at its place: a sort of the names would be 5 KB of code for this list only.
    let mut themes: Vec<Theme> = Vec::new();
    for theme in found {
        let name = theme.meta.name.to_lowercase();
        let at = themes.partition_point(|other| other.meta.name.to_lowercase() <= name);
        themes.insert(at, theme);
    }
    themes
}

/// Stores `theme` in `dir` and returns the name it got: its own, or with a number when `builtin`
/// or another theme has it. A theme that is already there is not stored twice.
///
/// # Errors
/// [`ConfigError::Io`], or [`ConfigError::Invalid`] when the directory is full
/// ([`MAX_USER_THEMES`]).
pub fn add_user_theme(
    dir: &Path,
    mut theme: Theme,
    builtin: &[&str],
) -> Result<String, ConfigError> {
    let known = user_themes(dir);
    if known.len() >= MAX_USER_THEMES {
        return Err(ConfigError::Invalid(format!("more than {MAX_USER_THEMES} themes")));
    }
    let own = theme.meta.name.clone();
    // One more try than names taken always finds a free one.
    for number in 1..=known.len() + builtin.len() + 1 {
        if number > 1 {
            theme.meta.name = format!("{own} {number}");
        }
        if known.contains(&theme) {
            return Ok(theme.meta.name);
        }
        let name = theme.meta.name.as_str();
        let is_taken = builtin.contains(&name) || known.iter().any(|other| other.meta.name == name);
        if !is_taken {
            break;
        }
    }
    let path = free_path(dir, &slug(&theme.meta.name))?;
    store::save(&path, &theme, &THEME_SCHEMA)?;
    Ok(theme.meta.name)
}

/// A file name no file has; two names can have one slug (`Día` and `Dia`).
fn free_path(dir: &Path, slug: &str) -> Result<std::path::PathBuf, ConfigError> {
    (1..=MAX_USER_THEMES)
        .map(|number| match number {
            1 => dir.join(format!("{FILE_PREFIX}{slug}.toml")),
            _ => dir.join(format!("{FILE_PREFIX}{slug}-{number}.toml")),
        })
        .find(|path| !path.exists())
        .ok_or_else(|| ConfigError::Invalid("no free file name".to_owned()))
}

fn slug(name: &str) -> String {
    let dashed = name.chars().take(MAX_SLUG_CHARS);
    dashed
        .map(|ch| if ch.is_ascii_alphanumeric() { ch.to_ascii_lowercase() } else { '-' })
        .collect()
}

#[cfg(test)]
mod tests;
