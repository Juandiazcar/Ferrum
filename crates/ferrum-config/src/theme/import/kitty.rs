//! Kitty: one `name value` per line; the theme's name is in a `## name: …` comment.

use super::{Named, color};

pub(super) fn parse(text: &str) -> Named {
    let mut out = Named::default();
    for line in text.lines().map(str::trim) {
        if let Some(comment) = line.strip_prefix("##") {
            if let Some((key, value)) = comment.split_once(':') {
                match key.trim() {
                    "name" => out.name = Some(value.trim().to_owned()),
                    "author" => out.author = Some(value.trim().to_owned()),
                    _ => {}
                }
            }
            continue;
        }
        let Some((key, value)) = line.split_once(char::is_whitespace) else { continue };
        // `none` and `background` are no colors: the cursor and the selection then follow the
        // cell, which is what a theme without them gets.
        let value = color(value.trim());
        let found = &mut out.found;
        match key {
            "foreground" => found.foreground = value,
            "background" => found.background = value,
            "cursor" => found.cursor = value,
            "cursor_text_color" => found.cursor_text = value,
            "selection_background" => found.selection_bg = value,
            "selection_foreground" => found.selection_fg = value,
            _ => {
                let index = key.strip_prefix("color").and_then(|n| n.parse::<usize>().ok());
                if let Some(slot) = index.and_then(|index| found.ansi.get_mut(index)) {
                    *slot = value;
                }
            }
        }
    }
    out
}
