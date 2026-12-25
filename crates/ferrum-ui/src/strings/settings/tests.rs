//! The table against the model: nothing missing, nothing extra, the same bounds.

use std::cell::RefCell;
use std::collections::BTreeSet;

use ferrum_config::{Change, Profile, SettingValue, Settings, Values};
use serde::de::{DeserializeOwned, Deserializer, Error as _, MapAccess, Visitor};

use super::*;

/// Reads a model from its default value and writes down the fields of every struct in it, also
/// the optional ones that are not set.
#[derive(Clone)]
struct Probe<'a> {
    value: toml::Value,
    path: String,
    fields: &'a RefCell<BTreeSet<String>>,
}

impl<'de> Deserializer<'de> for Probe<'_> {
    type Error = toml::de::Error;

    fn deserialize_struct<V: Visitor<'de>>(
        self,
        _name: &'static str,
        fields: &'static [&'static str],
        visitor: V,
    ) -> Result<V::Value, Self::Error> {
        let mut table = self.value.as_table().cloned().unwrap_or_default();
        self.fields.borrow_mut().remove(&self.path);
        let mut items = Vec::new();
        for name in fields {
            let dot = if self.path.is_empty() { "" } else { "." };
            let path = format!("{}{dot}{name}", self.path);
            self.fields.borrow_mut().insert(path.clone());
            if let Some(value) = table.remove(*name) {
                items.push((*name, Probe { value, path, fields: self.fields }));
            }
        }
        visitor.visit_map(Items(items, None))
    }

    fn deserialize_any<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, Self::Error> {
        self.value.deserialize_any(visitor)
    }

    fn deserialize_option<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, Self::Error> {
        visitor.visit_some(self)
    }

    fn deserialize_enum<V: Visitor<'de>>(
        self,
        name: &'static str,
        variants: &'static [&'static str],
        visitor: V,
    ) -> Result<V::Value, Self::Error> {
        self.value.deserialize_enum(name, variants, visitor)
    }

    fn deserialize_newtype_struct<V: Visitor<'de>>(
        self,
        _name: &'static str,
        visitor: V,
    ) -> Result<V::Value, Self::Error> {
        visitor.visit_newtype_struct(self)
    }

    serde::forward_to_deserialize_any! {
        bool i8 i16 i32 i64 i128 u8 u16 u32 u64 u128 f32 f64 char str string bytes byte_buf unit
        unit_struct seq tuple tuple_struct map identifier ignored_any
    }
}

struct Items<'a>(Vec<(&'static str, Probe<'a>)>, Option<Probe<'a>>);

impl<'de> MapAccess<'de> for Items<'_> {
    type Error = toml::de::Error;

    fn next_key_seed<K: serde::de::DeserializeSeed<'de>>(
        &mut self,
        seed: K,
    ) -> Result<Option<K::Value>, Self::Error> {
        let Some((name, probe)) = self.0.pop() else { return Ok(None) };
        self.1 = Some(probe);
        seed.deserialize(serde::de::value::StrDeserializer::new(name)).map(Some)
    }

    fn next_value_seed<V: serde::de::DeserializeSeed<'de>>(
        &mut self,
        seed: V,
    ) -> Result<V::Value, Self::Error> {
        seed.deserialize(self.1.take().ok_or_else(|| Self::Error::custom("no value"))?)
    }
}

/// The settings of `T`, by key.
fn fields_of<T: DeserializeOwned + serde::Serialize>(model: &T) -> BTreeSet<String> {
    let fields = RefCell::default();
    let value = toml::Value::try_from(model).unwrap();
    let _read = T::deserialize(Probe { value, path: String::new(), fields: &fields }).unwrap();
    fields.into_inner()
}

fn table() -> impl Iterator<Item = &'static Setting> {
    GROUPS.iter().flat_map(|group| group.settings).filter(|setting| !setting.key.is_empty())
}

/// WP-13 exit: "every setting reachable". A field added to the model fails here until it is in
/// the table.
#[test]
fn every_setting_of_the_model_is_in_the_table_once() {
    let known: BTreeSet<String> = table().map(|setting| setting.key.to_owned()).collect();
    for key in &known {
        let sections: Vec<Section> = GROUPS
            .iter()
            .filter(|group| group.settings.iter().any(|setting| setting.key == key))
            .map(|group| group.section)
            .collect();
        // `docs/09` §8 lists the image cache in both.
        if key == "performance.image_cache_mib" {
            assert_eq!(sections, [Section::Terminal, Section::Performance]);
        } else {
            assert_eq!(sections.len(), 1, "{key} is there twice");
        }
    }
    let model = fields_of(&Settings::default());
    assert!(model.contains("terminal.clips_dir"), "optional settings count: {model:?}");
    assert_eq!(known, model);
    let profile: BTreeSet<String> = PROFILE.iter().map(|s| s.key.to_owned()).collect();
    assert_eq!(profile, fields_of(&Profile::new("a", "b")));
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
    for setting in GROUPS.iter().flat_map(|group| group.settings).chain(PROFILE).chain(START) {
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
