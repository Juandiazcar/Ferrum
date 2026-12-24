//! The `xterm-ferrum` terminfo entry (`FR-TERM-001`), read from its source: its tests compare it
//! with what the terminal answers and what the keys send.

use std::collections::BTreeMap;

/// The source.
const SOURCE: &str = include_str!("../../../assets/terminfo/xterm-ferrum.terminfo");

/// The capabilities by name with their bytes: `\E` and `^?` decoded, parameters (`%…`) as they
/// are. Booleans are empty; numbers are left out.
pub fn strings() -> BTreeMap<&'static str, Vec<u8>> {
    let body = SOURCE.lines().filter(|line| line.starts_with('\t'));
    let fields = body.flat_map(|line| line.trim().split(',')).map(str::trim);
    fields
        .filter(|field| !field.is_empty())
        .map(|field| {
            let (name, value) = field.split_once('=').unwrap_or((field, ""));
            (name, bytes(value))
        })
        .collect()
}

fn bytes(value: &str) -> Vec<u8> {
    let mut out = Vec::new();
    let mut chars = value.chars();
    while let Some(ch) = chars.next() {
        let decoded = match ch {
            '\\' => match chars.next() {
                Some('E') => '\u{1b}',
                Some('n') => '\n',
                Some('r') => '\r',
                Some(other) => other,
                None => ch,
            },
            '^' => match chars.next() {
                Some('?') => '\u{7f}',
                Some(other) => char::from_u32(u32::from(other) & 0x1f).unwrap_or(other),
                None => ch,
            },
            other => other,
        };
        out.extend(decoded.to_string().bytes());
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_entry_is_read() {
        let caps = strings();
        assert_eq!(caps["kbs"], [0x7f]);
        assert_eq!(caps["cub1"], [8]);
        assert_eq!(caps["home"], b"\x1b[H");
        assert_eq!(caps["Smulx"], b"\x1b[4:%p1%dm");
        assert_eq!(caps["Tc"], b"");
    }
}
