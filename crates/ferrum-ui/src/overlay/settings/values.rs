//! A setting's value as the text of its field, and back, with the reason when the text is no
//! value of its kind.

use std::path::{Component, Path};

use ferrum_config::{Rgb, SettingValue};

use crate::strings::settings::{self as text, Kind};

/// Why a text is no value.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Refused(pub(super) String);

impl From<&str> for Refused {
    fn from(why: &str) -> Self {
        Self(why.to_owned())
    }
}

/// The text of `value` in a field.
pub(super) fn shown(value: Option<&SettingValue>) -> String {
    match value {
        None => String::new(),
        Some(SettingValue::Bool(on)) => (if *on { text::ON } else { text::OFF }).to_owned(),
        Some(SettingValue::Int(number)) => number.to_string(),
        Some(SettingValue::Float(number)) => number.to_string(),
        Some(SettingValue::Text(value)) => value.clone(),
        Some(SettingValue::List(items)) => {
            items.iter().map(|item| quoted(item)).collect::<Vec<_>>().join(" ")
        }
        Some(SettingValue::Map(items)) => items
            .iter()
            .map(|(name, value)| quoted(&format!("{name}={value}")))
            .collect::<Vec<_>>()
            .join(" "),
    }
}

/// The value `typed` means for a setting of `kind`; `None` when it is empty and the setting then
/// is not set.
pub(super) fn parsed(kind: Kind, typed: &str) -> Result<Option<SettingValue>, Refused> {
    let typed = typed.trim();
    Ok(Some(match kind {
        Kind::Whole(min, max, _) => {
            let number = typed.parse().ok().filter(|number| (min..=max).contains(number));
            SettingValue::Int(number.ok_or_else(|| bounds(&min, &max))?)
        }
        Kind::Decimal(min, max, _) => {
            // A decimal comma, as many keyboards and languages write it.
            let number = typed.replace(',', ".").parse().ok();
            let number = number.filter(|number| (min..=max).contains(number));
            SettingValue::Float(number.ok_or_else(|| bounds(&min, &max))?)
        }
        Kind::Color | Kind::OptionalText if typed.is_empty() => return Ok(None),
        Kind::Color => SettingValue::Text(Rgb::parse(typed).ok_or(text::BAD_COLOR)?.to_string()),
        Kind::Words | Kind::Fonts => SettingValue::List(words(typed)),
        Kind::Pairs => SettingValue::Map(pairs(typed).ok_or(text::BAD_PAIRS)?),
        _ => SettingValue::Text(typed.to_owned()),
    }))
}

/// `number` moved `steps` steps within its bounds; `None` for a kind without steps.
pub(super) fn stepped(kind: Kind, value: &SettingValue, steps: i8) -> Option<SettingValue> {
    Some(match (kind, value) {
        (Kind::Whole(min, max, step), SettingValue::Int(number)) => SettingValue::Int(
            number.saturating_add(step.saturating_mul(steps.into())).clamp(min, max),
        ),
        (Kind::Decimal(min, max, step), SettingValue::Float(number)) => {
            /// Decimals kept: what a step can change, without the noise of binary fractions.
            const PLACES: f64 = 1_000.0;
            let moved = number + step * f64::from(steps);
            SettingValue::Float(((moved * PLACES).round() / PLACES).clamp(min, max))
        }
        _ => return None,
    })
}

fn bounds(min: &impl ToString, max: &impl ToString) -> Refused {
    Refused(
        text::NUMBER_BOUNDS.replace(text::A, &min.to_string()).replace(text::B, &max.to_string()),
    )
}

/// Whether `typed` can be the text of the setting `key`: what the model takes but a person did
/// not mean.
pub(super) fn checked(key: &str, value: Option<&SettingValue>) -> Result<(), Refused> {
    let name = key.rsplit('.').next().unwrap_or(key);
    match value {
        Some(SettingValue::Text(path)) if matches!(name, "clips_dir" | "cwd") => {
            if Path::new(path).is_absolute() { Ok(()) } else { Err(text::NOT_ABSOLUTE.into()) }
        }
        Some(SettingValue::Text(path)) if name == "subdir" => {
            let mut parts = Path::new(path).components();
            let is_below = parts.all(|part| matches!(part, Component::Normal(_)));
            if is_below { Ok(()) } else { Err(text::NOT_BELOW.into()) }
        }
        Some(SettingValue::Text(value)) if matches!(name, "name" | "command") => {
            if value.is_empty() { Err(text::EMPTY.into()) } else { Ok(()) }
        }
        _ => Ok(()),
    }
}

/// `text` cut at its spaces, except inside double quotes; `\"` and `\\` inside them stand for
/// themselves.
fn words(text: &str) -> Vec<String> {
    let (mut words, mut word, mut is_quoted, mut has_word) =
        (Vec::new(), String::new(), false, false);
    let mut chars = text.chars().peekable();
    while let Some(ch) = chars.next() {
        match ch {
            '"' => (is_quoted, has_word) = (!is_quoted, true),
            '\\' if is_quoted && matches!(chars.peek(), Some('"' | '\\')) => {
                word.extend(chars.next());
            }
            ch if ch.is_whitespace() && !is_quoted => {
                if std::mem::take(&mut has_word) {
                    words.push(std::mem::take(&mut word));
                }
            }
            ch => {
                word.push(ch);
                has_word = true;
            }
        }
    }
    if has_word {
        words.push(word);
    }
    words
}

/// `word` as [`words`] reads it back.
fn quoted(word: &str) -> String {
    if !word.is_empty() && !word.contains(|ch: char| ch.is_whitespace() || ch == '"') {
        return word.to_owned();
    }
    format!("\"{}\"", word.replace('\\', "\\\\").replace('"', "\\\""))
}

fn pairs(text: &str) -> Option<Vec<(String, String)>> {
    let pair = |word: String| {
        let (name, value) = word.split_once('=')?;
        (!name.is_empty()).then(|| (name.to_owned(), value.to_owned()))
    };
    words(text).into_iter().map(pair).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn words_come_back_as_they_were() {
        let list = ["-l", "a b", "", "say \"hi\"", r"C:\dir", r"C:\my dir\", "x=1"];
        let list: Vec<String> = list.map(str::to_owned).to_vec();
        let value = SettingValue::List(list);
        let text = shown(Some(&value));
        assert_eq!(parsed(Kind::Words, &text), Ok(Some(value)), "{text}");
        let map =
            SettingValue::Map(vec![("A".into(), "b c=d".into()), ("E".into(), String::new())]);
        let text = shown(Some(&map));
        assert_eq!(parsed(Kind::Pairs, &text), Ok(Some(map)), "{text}");
        assert!(parsed(Kind::Pairs, "A=1 B").is_err());
    }

    #[test]
    fn numbers_say_their_bounds() {
        let kind = Kind::Whole(1, 20, 1);
        assert_eq!(parsed(kind, " 7 "), Ok(Some(SettingValue::Int(7))));
        for bad in ["0", "21", "x", "", "1.5"] {
            assert_eq!(parsed(kind, bad), Err("Use a number from 1 to 20.".into()), "{bad}");
        }
        let kind = Kind::Decimal(0.8, 2.0, 0.05);
        assert_eq!(parsed(kind, "1,25"), Ok(Some(SettingValue::Float(1.25))));
        assert!(parsed(kind, "NaN").is_err() && parsed(kind, "inf").is_err());
        let up = stepped(kind, &SettingValue::Float(1.1), 1);
        assert_eq!(up, Some(SettingValue::Float(1.15)));
        assert_eq!(stepped(kind, &SettingValue::Float(2.0), 1), Some(SettingValue::Float(2.0)));
    }

    #[test]
    fn optional_values_and_paths() {
        assert_eq!(parsed(Kind::Color, ""), Ok(None));
        assert!(parsed(Kind::Color, "red").is_err());
        assert_eq!(parsed(Kind::Text, ""), Ok(Some(SettingValue::Text(String::new()))));
        let path =
            |path: &str| checked("terminal.clips_dir", Some(&SettingValue::Text(path.into())));
        assert!(path("clips").is_err());
        assert!(path(if cfg!(windows) { r"C:\clips" } else { "/clips" }).is_ok());
        let empty = SettingValue::Text(String::new());
        assert!(checked("shells.profiles.0.name", Some(&empty)).is_err());
    }
}
