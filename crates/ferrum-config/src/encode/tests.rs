use std::collections::BTreeMap;

use super::*;
use crate::{Keybindings, Settings, Theme};

/// Every kind of value `serde` knows.
#[derive(Serialize)]
struct Kinds {
    signed: (i8, i16, i32, i64),
    unsigned: (u8, u16, u32, u64),
    floats: [f64; 3],
    small: f32,
    letter: char,
    text: &'static str,
    here: Option<u8>,
    missing: Option<u8>,
    /// Holds a value that is not there: `toml` leaves the whole field out.
    holed: Vec<Option<u8>>,
    holed_variant: Shape,
    newtype: Newtype,
    tuple: Tuple,
    variants: Vec<Shape>,
    map: BTreeMap<char, Vec<u8>>,
    empty: BTreeMap<String, u8>,
}

#[derive(Serialize)]
struct Newtype(bool);

#[derive(Serialize)]
struct Tuple(bool, u8);

#[derive(Serialize)]
enum Shape {
    Unit,
    One(Option<f32>),
    Two(u8, bool),
    Many { on: bool, off: Option<bool> },
}

fn same_as_toml<T: Serialize>(value: &T) {
    let expected = Table::try_from(value).unwrap();
    // The texts: NaN is not equal to itself.
    assert_eq!(format!("{:?}", encode(value).unwrap()), format!("{expected:?}"));
}

#[test]
fn it_encodes_what_toml_encodes() {
    same_as_toml(&Settings::default());
    same_as_toml(&Keybindings::default());
    let theme = include_str!("../../../../assets/themes/ferrum-dark.toml");
    same_as_toml(&crate::store::parse::<Theme>(theme, &crate::THEME_SCHEMA).unwrap().0);
    let many = Shape::Many { on: true, off: None };
    same_as_toml(&Kinds {
        signed: (-1, -300, -70_000, i64::MIN),
        unsigned: (1, 300, 70_000, i64::MAX.unsigned_abs()),
        floats: [0.1, -f64::NAN, f64::INFINITY],
        small: 0.1,
        letter: 'ñ',
        text: "a\n\"b\"",
        here: Some(1),
        missing: None,
        holed: vec![Some(1), None],
        holed_variant: Shape::One(None),
        newtype: Newtype(true),
        tuple: Tuple(false, 2),
        variants: vec![Shape::Unit, Shape::One(Some(0.5)), Shape::Two(1, true), many],
        map: [('k', vec![1, 2])].into(),
        empty: BTreeMap::new(),
    });
    same_as_toml(&Shape::One(Some(1.5)));
}

#[test]
fn what_toml_has_no_form_for_is_refused() {
    fn refused<T: Serialize>(value: &T) {
        assert!(Table::try_from(value).is_err());
        assert!(encode(value).is_err());
    }
    refused(&1);
    refused(&None::<Kinds>);
    refused(&[1]);
    refused(&Shape::Unit);
    refused(&BTreeMap::from([("a", u64::MAX)]));
    refused(&BTreeMap::from([("a", vec![()])]));
    refused(&BTreeMap::from([(1, 1)]));
}
