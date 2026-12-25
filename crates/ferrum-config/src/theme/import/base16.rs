//! base16 schemes: `base00` to `base0F`, at the top level (the first format) or below `palette`
//! (the tinted-theming format).

use super::yaml::Yaml;
use super::{Named, color};

/// The base color of each ANSI color, as the base16 shell template assigns them.
const ANSI: [&str; 16] = [
    "base00", "base08", "base0B", "base0A", "base0D", "base0E", "base0C", "base05", "base03",
    "base08", "base0B", "base0A", "base0D", "base0E", "base0C", "base07",
];

/// `None` when it is no base16 scheme.
pub(super) fn from_yaml(yaml: &Yaml<'_>) -> Option<Named> {
    let base =
        |name: &str| yaml.get(&[name]).or_else(|| yaml.get(&["palette", name])).and_then(color);
    let background = base("base00")?;
    let mut out = Named {
        name: yaml.get(&["name"]).or_else(|| yaml.get(&["scheme"])).map(str::to_owned),
        author: yaml.get(&["author"]).map(str::to_owned),
        ..Named::default()
    };
    out.found.background = Some(background);
    out.found.foreground = base("base05");
    out.found.selection_bg = base("base02");
    out.found.ansi = ANSI.map(base);
    Some(out)
}
