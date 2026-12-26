use serde::Deserialize;

use super::*;
use crate::{Keybindings, Settings, Theme};

/// Every way to write a variant, and what the settings do not hold.
#[derive(Debug, Default, serde::Serialize, Deserialize)]
struct Shapes {
    pair: (u8, i64),
    letter: char,
    signed: i8,
    maybe: Option<u16>,
    variants: Vec<Shape>,
}

#[derive(Debug, serde::Serialize, Deserialize)]
enum Shape {
    Unit,
    One(f32),
    Many { on: bool, names: Vec<String> },
}

/// Every place in `value`, as the keys and indexes that lead there.
fn places(value: &Value, here: &[String], out: &mut Vec<Vec<String>>) {
    out.push(here.to_vec());
    let inner: Vec<(String, &Value)> = match value {
        Value::Table(table) => table.iter().map(|(k, v)| (k.clone(), v)).collect(),
        Value::Array(items) => items.iter().enumerate().map(|(i, v)| (i.to_string(), v)).collect(),
        _ => Vec::new(),
    };
    for (key, value) in inner {
        places(value, &[here, &[key]].concat(), out);
    }
}

fn at<'a>(value: &'a mut Value, place: &[String]) -> &'a mut Value {
    place.iter().fold(value, |value, key| match value {
        Value::Array(items) => items.get_mut(key.parse::<usize>().unwrap()).unwrap(),
        other => other.get_mut(key.as_str()).unwrap(),
    })
}

/// `T` decoded from `value` with every place replaced in turn by a value of each kind is what
/// `toml` decodes, or fails with the same text.
fn same_as_toml<T: DeserializeOwned + fmt::Debug>(value: &Value) {
    let others: Table = "a = true\nb = -7\nc = 70000\nd = 1.5\ne = 'Many'\nf = ''\n\
         g = 1979-05-27\nh = []\ni = [1, 2, 3]\nj = {}\nk = { Many = 1 }\nl = { Unit = [] }\n\
         m = { Unit = 2 }\nn = { One = 1, Many = 2 }\no = { One = 2 }"
        .parse()
        .unwrap();
    let mut all = Vec::new();
    places(value, &[], &mut all);
    for place in all.iter().skip(1) {
        for other in others.values() {
            let mut changed = value.clone();
            let old = std::mem::replace(at(&mut changed, place), other.clone());
            if old.is_table() && other.is_array() {
                continue; // the difference the module's documentation names
            }
            let Value::Table(table) = changed else { unreachable!() };
            let expected = T::deserialize(table.clone())
                .map_err(|error| ConfigError::Invalid(error.to_string()).to_string());
            let found = decode::<T>(table).map_err(|error| error.to_string());
            assert_eq!(format!("{found:?}"), format!("{expected:?}"), "{place:?} = {other}");
        }
    }
}

#[test]
fn it_decodes_what_toml_decodes_with_the_same_errors() {
    if !cfg!(miri) {
        // Did not end in 58 minutes under Miri, for more fields of the kinds `Shapes` has.
        same_as_toml::<Settings>(&Value::try_from(Settings::default()).unwrap());
        let theme = include_str!("../../../../assets/themes/ferrum-dark.toml");
        same_as_toml::<Theme>(&Value::Table(theme.parse().unwrap()));
    }
    same_as_toml::<Keybindings>(&Value::try_from(Keybindings::default()).unwrap());
    let many = Shape::Many { on: true, names: vec!["a".into()] };
    let variants = vec![Shape::Unit, Shape::One(0.5), many];
    let shapes = Shapes { letter: 'x', maybe: Some(1), variants, ..Shapes::default() };
    same_as_toml::<Shapes>(&Value::try_from(shapes).unwrap());
}

#[test]
fn a_structure_written_as_an_array_of_its_fields_is_refused() {
    let table: Table = "updates = []".parse().unwrap();
    let error = decode::<Settings>(table).unwrap_err().to_string();
    assert!(error.contains("invalid type: sequence, expected struct Updates"), "{error}");
}
