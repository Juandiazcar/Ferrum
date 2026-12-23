//! The commands of the kitty graphics protocol
//! (<https://sw.kovidgoyal.net/kitty/graphics-protocol/>, *Control data reference*).

/// Letters in both cases: the keys.
const KEYS: usize = 2 * LETTERS;
const LETTERS: usize = 26;

/// What a command asks for (key `a`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Action {
    /// `t`, the default: keep the image.
    Transmit,
    /// `T`: keep it and show it.
    TransmitAndShow,
    /// `q`: only say whether it could be shown.
    Query,
    /// `p`: show an image kept before.
    Show,
    /// `d`.
    Delete,
    /// Animation, and what a later version may have.
    Unsupported,
}

/// The keys and values of a command. Keys not given are 0, which the protocol takes as their
/// default.
#[derive(Clone, PartialEq, Eq)]
pub(crate) struct Command {
    values: [i64; KEYS],
    /// The keys given, a bit each.
    given: u64,
}

fn slot(key: u8) -> Option<usize> {
    match key {
        b'a'..=b'z' => Some(usize::from(key - b'a')),
        b'A'..=b'Z' => Some(usize::from(key - b'A') + LETTERS),
        _ => None,
    }
}

/// The value of `key`: a character for a few keys, a 32-bit number for the others.
fn value_of(key: u8, value: &[u8]) -> Option<i64> {
    if matches!(key, b'a' | b'd' | b'o' | b't') {
        return match value {
            [letter] => Some(i64::from(*letter)),
            _ => None,
        };
    }
    let number: i64 = std::str::from_utf8(value).ok()?.parse().ok()?;
    (i64::from(i32::MIN)..=i64::from(u32::MAX)).contains(&number).then_some(number)
}

impl Command {
    /// Reads `key=value,...`; `None` when it does not have that form, and is ignored as a whole.
    pub(crate) fn parse(control: &[u8]) -> Option<Self> {
        let mut command = Self { values: [0; KEYS], given: 0 };
        for pair in control.split(|&byte| byte == b',').filter(|pair| !pair.is_empty()) {
            let (&key, rest) = pair.split_first()?;
            let value = value_of(key, rest.strip_prefix(b"=")?)?;
            let slot = slot(key)?;
            *command.values.get_mut(slot)? = value;
            command.given |= 1 << slot;
        }
        Some(command)
    }

    fn value(&self, key: u8) -> i64 {
        slot(key).and_then(|slot| self.values.get(slot)).copied().unwrap_or(0)
    }

    /// The value of a key that is a count, a size or an id; a negative one counts as not given.
    pub(crate) fn number(&self, key: u8) -> u32 {
        u32::try_from(self.value(key)).unwrap_or(0)
    }

    /// The value of a key that is a character.
    pub(crate) fn letter(&self, key: u8) -> u8 {
        u8::try_from(self.value(key)).unwrap_or(0)
    }

    /// The stacking order (`z`).
    pub(crate) fn z(&self) -> i32 {
        i32::try_from(self.value(b'z')).unwrap_or(i32::MAX)
    }

    pub(crate) fn action(&self) -> Action {
        match self.letter(b'a') {
            0 | b't' => Action::Transmit,
            b'T' => Action::TransmitAndShow,
            b'q' => Action::Query,
            b'p' => Action::Show,
            b'd' => Action::Delete,
            _ => Action::Unsupported,
        }
    }

    /// Whether more of the image follows in another command.
    pub(crate) fn has_more(&self) -> bool {
        self.number(b'm') != 0
    }

    /// Whether it may be a part of an image begun before: it has no key but `m` and `q` (and the
    /// action, which some programs repeat).
    pub(crate) fn is_part(&self) -> bool {
        let allowed = b"amq".iter().copied().filter_map(slot);
        let allowed = allowed.fold(0u64, |bits, slot| bits | 1 << slot);
        self.given & !allowed == 0 && self.is_image()
    }

    /// Whether an image comes with it.
    pub(crate) fn is_image(&self) -> bool {
        matches!(self.action(), Action::Transmit | Action::TransmitAndShow | Action::Query)
    }

    /// The first command of an image, with the answers `last` wants (its `q`, if given).
    pub(crate) fn finished_by(mut self, last: &Self) -> Self {
        if let Some(slot) = slot(b'q').filter(|slot| last.given >> slot & 1 == 1)
            && let Some(value) = self.values.get_mut(slot)
        {
            *value = last.value(b'q');
        }
        self
    }
}

impl std::fmt::Debug for Command {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Command").field("action", &self.action()).finish_non_exhaustive()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn commands_are_read_whole_or_not_at_all() {
        let command = Command::parse(b"a=T,f=100,i=4294967295,z=-5,m=1").unwrap();
        assert_eq!((command.action(), command.number(b'f')), (Action::TransmitAndShow, 100));
        assert_eq!((command.number(b'i'), command.z()), (u32::MAX, -5));
        assert!(command.has_more() && !command.is_part());
        assert_eq!(command.number(b'z'), 0, "a size cannot be negative");
        assert_eq!(Command::parse(b"").unwrap().action(), Action::Transmit);
        for bad in ["a", "a=", "a=TT", "i=4294967296", "i=x", "1=2", "ii=3", "z=--1", "i=1;"] {
            assert_eq!(Command::parse(bad.as_bytes()), None, "{bad}");
        }
    }

    #[test]
    fn the_last_part_decides_the_answers() {
        let first = Command::parse(b"i=1,q=1,m=1").unwrap();
        let part = Command::parse(b"m=0").unwrap();
        assert!(part.is_part());
        assert_eq!(first.clone().finished_by(&part).number(b'q'), 1);
        let part = Command::parse(b"m=0,q=2").unwrap();
        assert_eq!(first.finished_by(&part).number(b'q'), 2);
    }
}
