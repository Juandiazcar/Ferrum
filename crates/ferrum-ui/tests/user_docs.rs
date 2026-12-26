//! The tables of the user documentation (`docs/user/`) are the ones of the code: every shortcut,
//! setting, default, bound and built-in theme. A failure prints the table to paste.

#![allow(clippy::unwrap_used, reason = "test code: a failed unwrap is a failed test")]

use std::fmt::Write as _;

use ferrum_config::{
    KEYBINDINGS_SCHEMA, Keybindings, SETTINGS_SCHEMA, SettingValue, Settings, THEME_SCHEMA, Theme,
    Values, store,
};
use ferrum_ui::strings::settings::{GROUPS, Kind, PROFILE, Section, Setting};
use ferrum_ui::{COMMANDS, builtin_themes};

const SHORTCUTS: &str = include_str!("../../../docs/user/shortcuts.md");
const SETTINGS: &str = include_str!("../../../docs/user/settings.md");
const THEMES: &str = include_str!("../../../docs/user/themes.md");

#[track_caller]
fn assert_has(page: &str, name: &str, table: &str) {
    assert!(page.contains(table), "docs/user/{name} does not have this table:\n\n{table}");
}

/// `text` as code in a table cell.
fn code(text: &str) -> String {
    let text = text.replace('|', "\\|");
    if text.contains('`') { format!("`` {text} ``") } else { format!("`{text}`") }
}

fn default_of(value: Option<SettingValue>) -> String {
    match value {
        Some(SettingValue::Bool(on)) => code(&on.to_string()),
        Some(SettingValue::Int(number)) => number.to_string(),
        Some(SettingValue::Float(number)) => number.to_string(),
        Some(SettingValue::Text(text)) if !text.is_empty() => code(&text),
        Some(SettingValue::List(items)) if !items.is_empty() => {
            items.iter().map(|item| code(item)).collect::<Vec<_>>().join(", ")
        }
        _ => "not set".to_owned(),
    }
}

fn values_of(kind: Kind) -> String {
    match kind {
        Kind::Toggle => "`true`, `false`".to_owned(),
        Kind::Whole(min, max, _) => format!("{min} to {max}"),
        // The bounds of the model are `f32`: 0.8, not 0.800000011920929.
        Kind::Decimal(min, max, _) => {
            let short = |bound: f64| (bound * 1_000.0).round() / 1_000.0;
            format!("{} to {}", short(min), short(max))
        }
        Kind::Choice(items) => {
            items.iter().map(|(value, _)| code(value)).collect::<Vec<_>>().join(", ")
        }
        Kind::Color => "`#rrggbb`".to_owned(),
        Kind::Theme => "a theme's name".to_owned(),
        Kind::Font => "a font's name".to_owned(),
        Kind::Ligatures => "list of font names".to_owned(),
        Kind::Words => "list of texts".to_owned(),
        Kind::Pairs => "`NAME = \"value\"` table".to_owned(),
        Kind::DefaultProfile => "a profile's name".to_owned(),
        Kind::Profiles => "see below".to_owned(),
        Kind::Fixed(_) => "cannot be changed".to_owned(),
        _ => "text".to_owned(),
    }
}

fn help_of(setting: &Setting) -> String {
    setting.help.replace("{a}", "the font in use").replace('|', "\\|")
}

fn section_table(section: Section, values: &Values) -> String {
    let mut table =
        "| Setting | Key | Default | Values | What it does |\n|---|---|---|---|---|\n".to_owned();
    let groups = GROUPS.iter().filter(|group| group.section == section);
    for setting in groups.flat_map(|group| group.settings).filter(|it| !it.key.is_empty()) {
        let default = match setting.kind {
            Kind::Fixed(text) => text.to_lowercase(),
            _ => default_of(values.get(setting.key)),
        };
        let (label, key, help) = (setting.label, setting.key, help_of(setting));
        let kind = values_of(setting.kind);
        writeln!(table, "| {label} | `{key}` | {default} | {kind} | {help} |").unwrap();
    }
    table
}

#[test]
fn the_shortcuts_page_lists_every_command_with_its_default_keys() {
    let mut table =
        "| Command | Linux, Windows | macOS | Name in the file |\n|---|---|---|---|\n".to_owned();
    let keys = |chord: &str| if chord.is_empty() { "none".to_owned() } else { code(chord) };
    for info in COMMANDS {
        let (other, mac) = (keys(info.chord), keys(info.chord_mac));
        writeln!(table, "| {} | {other} | {mac} | `{}` |", info.title, info.name).unwrap();
    }
    assert_has(SHORTCUTS, "shortcuts.md", &table);
}

#[test]
fn the_settings_page_lists_every_setting_with_its_default_and_bounds() {
    let values = Values::of(&Settings::default()).unwrap();
    for section in Section::ALL {
        let table = section_table(section, &values);
        if table.lines().count() > 2 {
            assert_has(SETTINGS, "settings.md", &table);
        }
    }
    let mut table = "| Setting | Key | Values | What it does |\n|---|---|---|---|\n".to_owned();
    for setting in PROFILE {
        let (label, key, help) = (setting.label, setting.key, help_of(setting));
        writeln!(table, "| {label} | `{key}` | {} | {help} |", values_of(setting.kind)).unwrap();
    }
    assert_has(SETTINGS, "settings.md", &table);
}

#[test]
fn the_themes_page_lists_the_built_in_themes() {
    let mut list = String::new();
    for theme in builtin_themes() {
        writeln!(list, "- {theme}").unwrap();
    }
    assert_has(THEMES, "themes.md", &list);
}

#[test]
fn the_example_files_are_valid() {
    let example = |page: &str| {
        let (_, rest) = page.split_once("```toml\n").unwrap();
        rest.split_once("```").unwrap().0.to_owned()
    };
    store::parse::<Theme>(&example(THEMES), &THEME_SCHEMA).unwrap();
    store::parse::<Settings>(&example(SETTINGS), &SETTINGS_SCHEMA).unwrap();
    let (keys, _) = store::parse::<Keybindings>(&example(SHORTCUTS), &KEYBINDINGS_SCHEMA).unwrap();
    assert!(keys.bindings.iter().all(|b| COMMANDS.iter().any(|c| b.action.as_str() == c.name)));
}
