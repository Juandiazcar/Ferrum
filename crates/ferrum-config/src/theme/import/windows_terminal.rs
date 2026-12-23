//! Windows Terminal: one color scheme object, or a `settings.json` or fragment with a `schemes`
//! list.

use super::json::{self, Json};
use super::{MAX_THEMES_PER_FILE, Named, ThemeImportError, color};

/// The names of the 16 colors, in ANSI order.
const ANSI: [&str; 16] = [
    "black",
    "red",
    "green",
    "yellow",
    "blue",
    "purple",
    "cyan",
    "white",
    "brightBlack",
    "brightRed",
    "brightGreen",
    "brightYellow",
    "brightBlue",
    "brightPurple",
    "brightCyan",
    "brightWhite",
];

pub(super) fn parse(text: &str) -> Result<Vec<Named>, ThemeImportError> {
    let root = json::parse(text).ok_or(ThemeImportError::Syntax)?;
    Ok(match root.get("schemes") {
        Some(Json::List(schemes)) => schemes.iter().take(MAX_THEMES_PER_FILE).map(scheme).collect(),
        _ => vec![scheme(&root)],
    })
}

fn scheme(object: &Json) -> Named {
    let get = |name: &str| object.get(name).and_then(Json::text).and_then(color);
    let mut out = Named {
        name: object.get("name").and_then(Json::text).map(str::to_owned),
        ..Named::default()
    };
    out.found.foreground = get("foreground");
    out.found.background = get("background");
    out.found.cursor = get("cursorColor");
    out.found.selection_bg = get("selectionBackground");
    out.found.ansi = ANSI.map(get);
    out
}
