//! Finding, setting and removing a value by its dotted name in a `TOML` table.

use toml::{Table, Value};

/// The value at `key`.
pub(super) fn get<'t>(table: &'t Table, key: &str) -> Option<&'t Value> {
    let mut names = key.split('.');
    let mut value = table.get(names.next()?)?;
    for name in names {
        value = match value {
            Value::Table(table) => table.get(name)?,
            Value::Array(items) => items.get(name.parse::<usize>().ok()?)?,
            _ => return None,
        };
    }
    Some(value)
}

/// Puts `new` at `key`, creating the sections on the way. `None` when the way leads through a
/// value that is no section.
pub(super) fn set(table: &mut Table, key: &str, new: Value) -> Option<()> {
    let Some((section, rest)) = key.split_once('.') else {
        table.insert(key.to_owned(), new);
        return Some(());
    };
    let next = table.entry(section).or_insert_with(|| Value::Table(Table::new()));
    set(next.as_table_mut()?, rest, new)
}

/// Takes `key` out; `Some` also when it is not there, `None` as for [`set`].
pub(super) fn remove(table: &mut Table, key: &str) -> Option<()> {
    let Some((section, rest)) = key.split_once('.') else {
        table.remove(key);
        return Some(());
    };
    match table.get_mut(section) {
        Some(next) => remove(next.as_table_mut()?, rest),
        None => Some(()),
    }
}
