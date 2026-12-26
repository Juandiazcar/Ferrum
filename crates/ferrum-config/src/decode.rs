//! Decoding a `TOML` table into a type of ours.
//!
//! `toml::Value` does the same by value and tries every visitor method for every field, and all
//! of it is compiled again for each type. This one borrows the table, calls only what a type asks
//! for and keeps the rest out of generic code (NFR-SIZE-01).
//!
//! For the files of Ferrum the values and the error texts are those of `toml`, except that a
//! structure must be a table and a project id a text. `toml` also takes an array, with the fields
//! in order or the 16 bytes of the id, and says other things of an array that is wrong. Nothing
//! writes either. No file of Ferrum has these shapes, which differ too:
//! - a variant with several unnamed fields: `toml` also takes a table with the keys `0`, `1`, and
//!   says other things of a wrong length or a value that is no array;
//! - a map whose keys are a derived newtype, and a `toml::value::Datetime` field: refused here.

use std::fmt;

use serde::de::value::StrDeserializer;
use serde::de::{
    DeserializeOwned, DeserializeSeed, Deserializer, EnumAccess, Error as _, Expected,
    IntoDeserializer as _, MapAccess, SeqAccess, Unexpected, VariantAccess, Visitor,
};
use toml::{Table, Value};

use crate::error::ConfigError;

/// Decodes `table`.
///
/// # Errors
/// [`ConfigError::Invalid`] when it is not a valid `T`.
pub(crate) fn decode<T: DeserializeOwned>(table: Table) -> Result<T, ConfigError> {
    T::deserialize(Decoder(&Value::Table(table)))
        .map_err(|error| ConfigError::Invalid(error.to_string()))
}

/// What is wrong, and the keys that lead there, innermost first. Boxed: every result of every
/// decoder carries it.
#[derive(Debug)]
struct DecodeError(Box<(String, Vec<String>)>);

impl DecodeError {
    #[inline(never)]
    fn mismatch(value: &Value, expected: &dyn Expected) -> Self {
        let text;
        let found = match value {
            Value::Boolean(v) => Unexpected::Bool(*v),
            Value::Integer(v) => Unexpected::Signed(*v),
            Value::Float(v) => Unexpected::Float(*v),
            Value::String(v) => Unexpected::Str(v),
            Value::Datetime(v) => {
                text = v.to_string();
                Unexpected::Str(&text)
            }
            Value::Array(_) => Unexpected::Seq,
            Value::Table(_) => Unexpected::Map,
        };
        Self::invalid_type(found, expected)
    }

    #[inline(never)]
    fn within(mut self, key: &str) -> Self {
        self.0.1.push(key.to_owned());
        self
    }
}

impl serde::de::Error for DecodeError {
    #[inline(never)]
    fn custom<T: fmt::Display>(message: T) -> Self {
        Self(Box::new((message.to_string(), Vec::new())))
    }
}

impl std::error::Error for DecodeError {}

impl fmt::Display for DecodeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let (message, keys) = &*self.0;
        writeln!(f, "{message}")?;
        if !keys.is_empty() {
            let path: Vec<&str> = keys.iter().rev().map(String::as_str).collect();
            writeln!(f, "in `{}`", path.join("."))?;
        }
        Ok(())
    }
}

/// Decodes one value.
#[derive(Clone, Copy)]
struct Decoder<'a>(&'a Value);

/// A visitor method for the values it takes; every other value is a mismatch.
macro_rules! typed {
    ($($method:ident: $($variant:ident => $visit:ident),+;)+) => {$(
        fn $method<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, DecodeError> {
            match self.0 {
                $(Value::$variant(v) => visitor.$visit(*v),)+
                other => Err(DecodeError::mismatch(other, &visitor)),
            }
        }
    )+};
}

impl<'de> Deserializer<'de> for Decoder<'_> {
    type Error = DecodeError;

    typed! {
        deserialize_bool: Boolean => visit_bool;
        deserialize_i8: Integer => visit_i64;
        deserialize_i16: Integer => visit_i64;
        deserialize_i32: Integer => visit_i64;
        deserialize_i64: Integer => visit_i64;
        deserialize_u8: Integer => visit_i64;
        deserialize_u16: Integer => visit_i64;
        deserialize_u32: Integer => visit_i64;
        deserialize_u64: Integer => visit_i64;
        deserialize_f32: Float => visit_f64, Integer => visit_i64;
        deserialize_f64: Float => visit_f64, Integer => visit_i64;
    }

    fn deserialize_any<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, DecodeError> {
        match self.0 {
            Value::Boolean(v) => visitor.visit_bool(*v),
            Value::Integer(v) => visitor.visit_i64(*v),
            Value::Float(v) => visitor.visit_f64(*v),
            Value::String(_) | Value::Datetime(_) => self.deserialize_str(visitor),
            Value::Array(_) => self.deserialize_seq(visitor),
            Value::Table(_) => self.deserialize_map(visitor),
        }
    }

    fn deserialize_str<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, DecodeError> {
        match self.0 {
            Value::String(v) => visitor.visit_str(v),
            Value::Datetime(v) => visitor.visit_str(&v.to_string()),
            other => Err(DecodeError::mismatch(other, &visitor)),
        }
    }

    fn deserialize_string<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, DecodeError> {
        self.deserialize_str(visitor)
    }

    fn deserialize_seq<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, DecodeError> {
        let Value::Array(values) = self.0 else {
            return Err(DecodeError::mismatch(self.0, &visitor));
        };
        let mut items = Items(values.iter());
        let value = visitor.visit_seq(&mut items)?;
        if items.0.len() == 0 {
            Ok(value)
        } else {
            Err(DecodeError::invalid_length(values.len(), &"fewer elements in array"))
        }
    }

    fn deserialize_tuple<V: Visitor<'de>>(
        self,
        _len: usize,
        visitor: V,
    ) -> Result<V::Value, DecodeError> {
        self.deserialize_seq(visitor)
    }

    fn deserialize_map<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, DecodeError> {
        let Value::Table(table) = self.0 else {
            return Err(DecodeError::mismatch(self.0, &visitor));
        };
        visitor.visit_map(Entries { iter: table.iter(), entry: None })
    }

    fn deserialize_struct<V: Visitor<'de>>(
        self,
        _name: &'static str,
        _fields: &'static [&'static str],
        visitor: V,
    ) -> Result<V::Value, DecodeError> {
        self.deserialize_map(visitor)
    }

    fn deserialize_enum<V: Visitor<'de>>(
        self,
        _name: &'static str,
        _variants: &'static [&'static str],
        visitor: V,
    ) -> Result<V::Value, DecodeError> {
        visitor.visit_enum(Variant::of(self.0)?)
    }

    // A missing field is what `None` is written as.
    fn deserialize_option<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, DecodeError> {
        visitor.visit_some(self)
    }

    fn deserialize_newtype_struct<V: Visitor<'de>>(
        self,
        _name: &'static str,
        visitor: V,
    ) -> Result<V::Value, DecodeError> {
        visitor.visit_newtype_struct(self)
    }

    fn deserialize_ignored_any<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, DecodeError> {
        visitor.visit_unit()
    }

    serde::forward_to_deserialize_any! {
        char bytes byte_buf unit unit_struct tuple_struct identifier
    }
}

/// The values of an array.
struct Items<'a>(std::slice::Iter<'a, Value>);

impl<'de> SeqAccess<'de> for Items<'_> {
    type Error = DecodeError;

    fn next_element_seed<T: DeserializeSeed<'de>>(
        &mut self,
        seed: T,
    ) -> Result<Option<T::Value>, DecodeError> {
        self.0.next().map(|value| seed.deserialize(Decoder(value))).transpose()
    }

    fn size_hint(&self) -> Option<usize> {
        Some(self.0.len())
    }
}

/// The entries of a table; `entry` is the one whose key was read last.
struct Entries<'a> {
    iter: toml::map::Iter<'a, String, Value>,
    entry: Option<(&'a str, &'a Value)>,
}

impl<'a> Entries<'a> {
    #[inline(never)]
    fn next_key(&mut self) -> Option<&'a str> {
        self.entry = self.iter.next().map(|(key, value)| (key.as_str(), value));
        self.entry.map(|(key, _)| key)
    }
}

impl<'de> MapAccess<'de> for Entries<'_> {
    type Error = DecodeError;

    fn next_key_seed<K: DeserializeSeed<'de>>(
        &mut self,
        seed: K,
    ) -> Result<Option<K::Value>, DecodeError> {
        self.next_key().map(|key| seed.deserialize(name(key))).transpose()
    }

    fn next_value_seed<T: DeserializeSeed<'de>>(
        &mut self,
        seed: T,
    ) -> Result<T::Value, DecodeError> {
        let Some((key, value)) = self.entry else {
            return Err(DecodeError::custom("value is missing"));
        };
        seed.deserialize(Decoder(value)).map_err(|error| error.within(key))
    }
}

fn name(key: &str) -> StrDeserializer<'_, DecodeError> {
    key.into_deserializer()
}

/// A variant of an enumeration: its name, or a table with its name as the one key.
struct Variant<'a> {
    name: &'a str,
    value: Option<&'a Value>,
}

impl<'a> Variant<'a> {
    #[inline(never)]
    fn of(value: &'a Value) -> Result<Self, DecodeError> {
        let table = match value {
            Value::String(name) => return Ok(Self { name, value: None }),
            Value::Table(table) => table,
            _ => return Err(DecodeError::invalid_type(Unexpected::UnitVariant, &"string only")),
        };
        let mut entries = table.iter();
        match (entries.next(), entries.next()) {
            (Some((name, value)), None) => Ok(Self { name, value: Some(value) }),
            (None, _) => Err(DecodeError::custom("wanted exactly 1 element, found 0 elements")),
            _ => Err(DecodeError::custom("wanted exactly 1 element, more than 1 element")),
        }
    }

    #[inline(never)]
    fn content(&self, expected: &'static str) -> Result<Decoder<'a>, DecodeError> {
        let missing = || DecodeError::invalid_type(Unexpected::UnitVariant, &expected);
        self.value.map(Decoder).ok_or_else(missing)
    }
}

impl<'de> EnumAccess<'de> for Variant<'_> {
    type Error = DecodeError;
    type Variant = Self;

    fn variant_seed<V: DeserializeSeed<'de>>(
        self,
        seed: V,
    ) -> Result<(V::Value, Self), DecodeError> {
        Ok((seed.deserialize(name(self.name))?, self))
    }
}

impl<'de> VariantAccess<'de> for Variant<'_> {
    type Error = DecodeError;

    fn unit_variant(self) -> Result<(), DecodeError> {
        match self.value {
            None => Ok(()),
            Some(Value::Array(values)) if values.is_empty() => Ok(()),
            Some(Value::Table(table)) if table.is_empty() => Ok(()),
            Some(Value::Array(_)) => Err(DecodeError::custom("expected empty array")),
            Some(Value::Table(_)) => Err(DecodeError::custom("expected empty table")),
            Some(other) => {
                let found = other.type_str();
                Err(DecodeError::custom(format_args!("expected table, found {found}")))
            }
        }
    }

    fn newtype_variant_seed<T: DeserializeSeed<'de>>(
        self,
        seed: T,
    ) -> Result<T::Value, DecodeError> {
        seed.deserialize(self.content("newtype variant")?)
    }

    fn tuple_variant<V: Visitor<'de>>(
        self,
        _len: usize,
        visitor: V,
    ) -> Result<V::Value, DecodeError> {
        self.content("tuple variant")?.deserialize_seq(visitor)
    }

    fn struct_variant<V: Visitor<'de>>(
        self,
        _fields: &'static [&'static str],
        visitor: V,
    ) -> Result<V::Value, DecodeError> {
        self.content("struct variant")?.deserialize_map(visitor)
    }
}

#[cfg(test)]
mod tests;
