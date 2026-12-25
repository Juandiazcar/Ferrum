//! The part of `YAML` theme files use: nested names by indentation, plain and quoted values,
//! comments, and an anchor (`&name`) used once by an alias (`*name`), as older Alacritty files
//! pick one of several schemes. Lists and `{…}` blocks are skipped.

use super::ThemeImportError;

/// Deepest nesting read: Alacritty themes nest 3 levels, 4 below `schemes`.
const MAX_DEPTH: usize = 8;
/// Most values kept. Reason: an Alacritty configuration with a dozen schemes has about 400.
const MAX_VALUES: usize = 4_096;

/// The values of a file.
#[derive(Debug, Default)]
pub(super) struct Yaml<'t> {
    /// The names leading to a value, and the value.
    values: Vec<(Path<'t>, &'t str)>,
    /// Anchored blocks: the anchor and the names leading to it.
    anchors: Vec<(&'t str, Path<'t>)>,
}

type Path<'t> = [&'t str; MAX_DEPTH];

pub(super) fn parse(text: &str) -> Result<Yaml<'_>, ThemeImportError> {
    let mut out = Yaml::default();
    let mut path: Path<'_> = Path::default();
    let mut indents = [0; MAX_DEPTH];
    let mut depth = 0;
    for line in text.lines() {
        let body = line.trim_start_matches(' ');
        let indent = line.len() - body.len();
        let is_skipped = ["#", "-", "%", "{", "}", "\r"].iter().any(|s| body.starts_with(s));
        if body.trim().is_empty() || is_skipped {
            continue;
        }
        let Some((name, value)) = split(body) else { return Err(ThemeImportError::Syntax) };
        while depth > 0 && indents.get(depth - 1).is_none_or(|parent| *parent >= indent) {
            depth -= 1;
        }
        let (Some(slot), Some(at)) = (path.get_mut(depth), indents.get_mut(depth)) else {
            return Err(ThemeImportError::Syntax);
        };
        (*slot, *at) = (name, indent);
        depth += 1;
        path.iter_mut().skip(depth).for_each(|name| *name = "");
        if let Some(anchor) = value.strip_prefix('&') {
            out.anchors.push((anchor, path));
        } else if !value.is_empty() {
            out.values.push((path, value));
        }
        if out.values.len().max(out.anchors.len()) > MAX_VALUES {
            return Err(ThemeImportError::Syntax);
        }
    }
    Ok(out)
}

impl Yaml<'_> {
    /// The value at `names`, through the alias its first name stands for.
    pub(super) fn get(&self, names: &[&str]) -> Option<&str> {
        self.at(names).or_else(|| {
            let (first, rest) = names.split_first()?;
            let alias = self.at(&[first])?.strip_prefix('*')?;
            let (_, block) = self.anchors.iter().rev().find(|(anchor, _)| *anchor == alias)?;
            let block = block.iter().copied().take_while(|name| !name.is_empty());
            let names: Vec<_> = block.chain(rest.iter().copied()).collect();
            self.at(&names)
        })
    }

    fn at(&self, names: &[&str]) -> Option<&str> {
        let wanted = |path: &Path<'_>| {
            path.iter().copied().eq(names
                .iter()
                .copied()
                .chain(std::iter::repeat_n("", MAX_DEPTH.saturating_sub(names.len()))))
        };
        self.values.iter().rev().find(|(path, _)| wanted(path)).map(|(_, value)| *value)
    }
}

/// `name: value  # comment`, without quotes; the value may be empty.
fn split(line: &str) -> Option<(&str, &str)> {
    let (name, value) = line.split_once(':')?;
    let value = value.trim();
    let value = match value.chars().next() {
        Some(quote @ ('"' | '\'')) => value.get(1..)?.split_once(quote)?.0,
        Some('#') => "",
        _ => value.split_once(" #").map_or(value, |(value, _)| value.trim_end()),
    };
    Some((name.trim().trim_matches(['"', '\'']), value))
}
