//! The table against the model: the same kinds and bounds.

use ferrum_config::{Change, SettingValue, Settings, Values};

use super::*;

fn table() -> impl Iterator<Item = &'static Setting> {
    GROUPS.iter().flat_map(|group| group.settings).filter(|setting| !setting.key.is_empty())
}

/// Every kind fits its setting: the bounds and the choices are the model's.
#[test]
fn every_kind_is_the_one_of_the_model() {
    let settings = Settings::default();
    let values = Values::of(&settings).unwrap();
    let takes = |key: &str, value| settings.changed(&[Change::set(key, value)]).is_ok();
    for setting in table() {
        let (key, value) = (setting.key, values.get(setting.key));
        match setting.kind {
            Kind::Toggle => assert!(matches!(value, Some(SettingValue::Bool(_))), "{key}"),
            Kind::Whole(min, max, step) => {
                assert!(matches!(value, Some(SettingValue::Int(_))) && step > 0, "{key}");
                for (number, fits) in [(min, true), (max, true), (min - 1, false), (max + 1, false)]
                {
                    assert_eq!(takes(key, SettingValue::Int(number)), fits, "{key} {number}");
                }
            }
            Kind::Decimal(min, max, step) => {
                assert!(matches!(value, Some(SettingValue::Float(_))) && step > 0.0, "{key}");
                for (number, fits) in
                    [(min, true), (max, true), (min - 0.1, false), (max + 0.1, false)]
                {
                    assert_eq!(takes(key, SettingValue::Float(number)), fits, "{key} {number}");
                }
            }
            Kind::Choice(choices) => {
                let Some(SettingValue::Text(value)) = value else { panic!("{key}") };
                assert!(choices.iter().any(|(name, _)| *name == value), "{key}: {value}");
                for (name, _) in choices {
                    assert!(takes(key, SettingValue::Text((*name).to_owned())), "{key} {name}");
                }
                assert!(!takes(key, SettingValue::Text("no such choice".to_owned())), "{key}");
            }
            Kind::Words | Kind::Ligatures => {
                let Some(value @ SettingValue::List(_)) = value else { panic!("{key}") };
                assert!(takes(key, value), "{key}");
            }
            Kind::Profiles => assert_eq!(value, Some(SettingValue::List(Vec::new()))),
            Kind::Color => {
                assert!(takes(key, SettingValue::Text("#010203".to_owned())), "{key}");
            }
            Kind::Fixed(_) => assert!(!takes(key, SettingValue::Text("on".to_owned())), "{key}"),
            _ => assert!(takes(key, SettingValue::Text("<".to_owned())), "{key}"),
        }
    }
}

/// The embedded font draws every text (a missing glyph would start a system font scan), and the
/// texts follow `docs/09` §11.
#[test]
fn the_texts_are_plain() {
    for setting in GROUPS.iter().flat_map(|group| group.settings).chain(PROFILE) {
        assert!(setting.label.is_ascii() && setting.help.is_ascii(), "{}", setting.label);
        assert!(setting.help.ends_with('.'), "{}", setting.help);
        assert!(!setting.help.contains('\n') && setting.help.len() <= 120, "{}", setting.help);
    }
    let profiles = GROUPS.get(PROFILES_GROUP).and_then(|group| group.settings.first());
    assert_eq!(profiles.map(|setting| setting.kind), Some(Kind::Profiles));
}

/// `docs/09` §8: "Changes apply live". The daemon gives a changed setting to the open sessions
/// too, so no line may say otherwise; a profile is what a session starts with.
#[test]
fn no_setting_says_that_it_waits_for_new_sessions() {
    for setting in table().filter(|setting| !setting.key.starts_with("shells.")) {
        assert!(!setting.help.contains("new sessions"), "{}: {}", setting.key, setting.help);
    }
}
