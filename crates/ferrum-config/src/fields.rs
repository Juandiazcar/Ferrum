//! Reading the structures of the settings.

use serde::Deserialize;
use serde::de::MapAccess;

/// Implements `Deserialize` for a structure with a `Default`: a field that is missing keeps its
/// default, an unknown key is ignored. As the derive with `#[serde(default)]`, which compiles
/// about 700 bytes for each field (NFR-SIZE-01); a field left out here does not compile. An array
/// of the fields in order, which the derive also takes, is refused.
macro_rules! read_fields {
    ($type:ident { $($field:ident),+ $(,)? }) => {
        impl<'de> ::serde::Deserialize<'de> for $type {
            fn deserialize<D: ::serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
                struct Fields($type);

                impl<'de> ::serde::de::Visitor<'de> for Fields {
                    type Value = $type;

                    fn expecting(&self, f: &mut ::std::fmt::Formatter<'_>) -> ::std::fmt::Result {
                        f.write_str(concat!("struct ", stringify!($type)))
                    }

                    fn visit_map<A: ::serde::de::MapAccess<'de>>(
                        mut self,
                        mut map: A,
                    ) -> Result<$type, A::Error> {
                        let $type { $($field),+ } = &mut self.0;
                        while let Some(key) = map.next_key::<String>()? {
                            match key.as_str() {
                                $(stringify!($field) => $crate::fields::read(&mut map, $field)?,)+
                                _ => {
                                    map.next_value::<::serde::de::IgnoredAny>()?;
                                }
                            }
                        }
                        Ok(self.0)
                    }
                }

                const FIELDS: &[&str] = &[$(stringify!($field)),+];
                deserializer.deserialize_struct(stringify!($type), FIELDS, Fields($type::default()))
            }
        }
    };
}

pub(crate) use read_fields;

/// Reads the next value into `field`. One copy for each type, not for each field.
#[inline(never)]
pub(crate) fn read<'de, T: Deserialize<'de>, A: MapAccess<'de>>(
    map: &mut A,
    field: &mut T,
) -> Result<(), A::Error> {
    *field = map.next_value()?;
    Ok(())
}
