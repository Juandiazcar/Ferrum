//! Encoding a value of ours as a `TOML` table.
//!
//! `toml::Table::try_from` does the same, but the code that keeps an entry is compiled again for
//! the type of each field. Here only the call of the field's own serializer is (NFR-SIZE-01, as
//! [`crate::decode`]). The tables are those of `toml`; only the texts of the errors differ.

use serde::Serialize;
use serde::ser::{
    Error as _, SerializeMap, SerializeSeq, SerializeStruct, SerializeStructVariant,
    SerializeTuple, SerializeTupleStruct, SerializeTupleVariant, Serializer,
};
use toml::ser::Error;
use toml::{Table, Value};

/// A value, or `None` for one that is not there or holds one that is not: its field is left out.
type Encoded = Result<Option<Value>, Error>;

/// Encodes `value`.
///
/// # Errors
/// When `value` is no table, or holds what `TOML` has no form for.
pub(crate) fn encode<T: Serialize + ?Sized>(value: &T) -> Result<Table, Error> {
    table(value.serialize(Encoder)?)
}

fn table(value: Option<Value>) -> Result<Table, Error> {
    match value {
        Some(Value::Table(table)) => Ok(table),
        _ => Err(Error::custom("the value is not a table")),
    }
}

fn unsupported(what: &str) -> Encoded {
    Err(Error::custom(format_args!("unsupported type: {what}")))
}

/// `value` as the content of `variant` of an enum, if it is one.
fn of_variant(variant: Option<&'static str>, value: Value) -> Value {
    let Some(variant) = variant else { return value };
    let mut table = Table::new(); // not collected, which compiles a sort for the entries
    table.insert(variant.to_owned(), value);
    Value::Table(table)
}

struct Encoder;

impl Serializer for Encoder {
    type Ok = Option<Value>;
    type Error = Error;
    type SerializeSeq = Items;
    type SerializeTuple = Items;
    type SerializeTupleStruct = Items;
    type SerializeTupleVariant = Items;
    type SerializeMap = Entries;
    type SerializeStruct = Entries;
    type SerializeStructVariant = Entries;

    fn serialize_bool(self, value: bool) -> Encoded {
        Ok(Some(Value::Boolean(value)))
    }

    fn serialize_i8(self, value: i8) -> Encoded {
        self.serialize_i64(value.into())
    }

    fn serialize_i16(self, value: i16) -> Encoded {
        self.serialize_i64(value.into())
    }

    fn serialize_i32(self, value: i32) -> Encoded {
        self.serialize_i64(value.into())
    }

    fn serialize_i64(self, value: i64) -> Encoded {
        Ok(Some(Value::Integer(value)))
    }

    fn serialize_u8(self, value: u8) -> Encoded {
        self.serialize_i64(value.into())
    }

    fn serialize_u16(self, value: u16) -> Encoded {
        self.serialize_i64(value.into())
    }

    fn serialize_u32(self, value: u32) -> Encoded {
        self.serialize_i64(value.into())
    }

    fn serialize_u64(self, value: u64) -> Encoded {
        self.serialize_i64(i64::try_from(value).map_err(Error::custom)?)
    }

    fn serialize_f32(self, value: f32) -> Encoded {
        self.serialize_f64(value.into())
    }

    fn serialize_f64(self, value: f64) -> Encoded {
        // `toml` writes no sign for NaN either.
        Ok(Some(Value::Float(if value.is_nan() { value.copysign(1.0) } else { value })))
    }

    fn serialize_char(self, value: char) -> Encoded {
        Ok(Some(Value::String(value.into())))
    }

    fn serialize_str(self, value: &str) -> Encoded {
        Ok(Some(Value::String(value.to_owned())))
    }

    fn serialize_bytes(self, value: &[u8]) -> Encoded {
        Ok(Some(Value::Array(value.iter().map(|&byte| Value::Integer(byte.into())).collect())))
    }

    fn serialize_none(self) -> Encoded {
        Ok(None)
    }

    fn serialize_some<T: Serialize + ?Sized>(self, value: &T) -> Encoded {
        value.serialize(self)
    }

    fn serialize_unit(self) -> Encoded {
        unsupported("unit")
    }

    fn serialize_unit_struct(self, name: &'static str) -> Encoded {
        unsupported(name)
    }

    fn serialize_unit_variant(self, _: &'static str, _: u32, variant: &'static str) -> Encoded {
        self.serialize_str(variant)
    }

    fn serialize_newtype_struct<T: Serialize + ?Sized>(
        self,
        _: &'static str,
        value: &T,
    ) -> Encoded {
        value.serialize(self)
    }

    fn serialize_newtype_variant<T: Serialize + ?Sized>(
        self,
        _: &'static str,
        _: u32,
        variant: &'static str,
        value: &T,
    ) -> Encoded {
        Ok(value.serialize(self)?.map(|value| of_variant(Some(variant), value)))
    }

    fn serialize_seq(self, _: Option<usize>) -> Result<Items, Error> {
        Ok(Items { variant: None, items: Some(Vec::new()) })
    }

    fn serialize_tuple(self, _: usize) -> Result<Items, Error> {
        self.serialize_seq(None)
    }

    fn serialize_tuple_struct(self, _: &'static str, _: usize) -> Result<Items, Error> {
        self.serialize_seq(None)
    }

    fn serialize_tuple_variant(
        self,
        _: &'static str,
        _: u32,
        variant: &'static str,
        _: usize,
    ) -> Result<Items, Error> {
        Ok(Items { variant: Some(variant), items: Some(Vec::new()) })
    }

    fn serialize_map(self, _: Option<usize>) -> Result<Entries, Error> {
        Ok(Entries { variant: None, table: Table::new(), key: String::new() })
    }

    fn serialize_struct(self, _: &'static str, _: usize) -> Result<Entries, Error> {
        self.serialize_map(None)
    }

    fn serialize_struct_variant(
        self,
        _: &'static str,
        _: u32,
        variant: &'static str,
        _: usize,
    ) -> Result<Entries, Error> {
        Ok(Entries { variant: Some(variant), table: Table::new(), key: String::new() })
    }
}

/// The elements of an array; no array at all once one of them is not there.
struct Items {
    variant: Option<&'static str>,
    items: Option<Vec<Value>>,
}

impl Items {
    fn push(&mut self, item: Encoded) -> Result<(), Error> {
        match (item?, &mut self.items) {
            (Some(item), Some(items)) => items.push(item),
            _ => self.items = None,
        }
        Ok(())
    }

    fn finish(self) -> Option<Value> {
        self.items.map(|items| of_variant(self.variant, Value::Array(items)))
    }
}

/// The entries of a table.
struct Entries {
    variant: Option<&'static str>,
    table: Table,
    /// The key of a map whose value comes next.
    key: String,
}

impl Entries {
    fn put(&mut self, key: &str, value: Encoded) -> Result<(), Error> {
        if let Some(value) = value? {
            self.table.insert(key.to_owned(), value);
        }
        Ok(())
    }

    fn finish(self) -> Value {
        of_variant(self.variant, Value::Table(self.table))
    }
}

/// The traits of `serde` that take one element after the other.
macro_rules! items {
    ($($name:ident :: $method:ident),*) => {$(
        impl $name for Items {
            type Ok = Option<Value>;
            type Error = Error;

            fn $method<T: Serialize + ?Sized>(&mut self, value: &T) -> Result<(), Error> {
                self.push(value.serialize(Encoder))
            }

            fn end(self) -> Encoded {
                Ok(self.finish())
            }
        }
    )*};
}
items!(
    SerializeSeq::serialize_element,
    SerializeTuple::serialize_element,
    SerializeTupleStruct::serialize_field,
    SerializeTupleVariant::serialize_field
);

/// The traits of `serde` that take the fields of a structure.
macro_rules! fields {
    ($($name:ident),*) => {$(
        impl $name for Entries {
            type Ok = Option<Value>;
            type Error = Error;

            fn serialize_field<T: Serialize + ?Sized>(
                &mut self,
                key: &'static str,
                value: &T,
            ) -> Result<(), Error> {
                self.put(key, value.serialize(Encoder))
            }

            fn end(self) -> Encoded {
                Ok(Some(self.finish()))
            }
        }
    )*};
}
fields!(SerializeStruct, SerializeStructVariant);

impl SerializeMap for Entries {
    type Ok = Option<Value>;
    type Error = Error;

    fn serialize_key<T: Serialize + ?Sized>(&mut self, key: &T) -> Result<(), Error> {
        let Some(Value::String(key)) = key.serialize(Encoder)? else {
            return Err(Error::custom("map key was not a string"));
        };
        self.key = key;
        Ok(())
    }

    fn serialize_value<T: Serialize + ?Sized>(&mut self, value: &T) -> Result<(), Error> {
        let key = std::mem::take(&mut self.key);
        self.put(&key, value.serialize(Encoder))
    }

    fn end(self) -> Encoded {
        Ok(Some(self.finish()))
    }
}

#[cfg(test)]
mod tests;
