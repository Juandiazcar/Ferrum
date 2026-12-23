//! The `JSON` of Windows Terminal, which allows comments and trailing commas. Numbers, `true`,
//! `false` and `null` are kept as [`Json::Other`]: a color scheme has none.

/// Deepest nesting read: `settings.json` nests 6 levels at most.
const MAX_DEPTH: usize = 32;
/// Most values read. Reason: a settings file with 64 schemes has about 1 500; it bounds the
/// memory of a hostile file to about 1 MiB.
const MAX_VALUES: usize = 16_384;

#[derive(Debug, PartialEq)]
pub(super) enum Json {
    Text(String),
    List(Vec<Json>),
    Object(Vec<(String, Json)>),
    Other,
}

impl Json {
    pub(super) fn get(&self, name: &str) -> Option<&Self> {
        let Self::Object(members) = self else { return None };
        members.iter().find(|(key, _)| key == name).map(|(_, value)| value)
    }

    pub(super) fn text(&self) -> Option<&str> {
        if let Self::Text(text) = self { Some(text) } else { None }
    }
}

pub(super) fn parse(text: &str) -> Option<Json> {
    let mut reader = Reader { rest: text, values: 0 };
    let value = reader.value(0)?;
    reader.skip_blank()?;
    reader.rest.is_empty().then_some(value)
}

struct Reader<'t> {
    rest: &'t str,
    values: usize,
}

impl Reader<'_> {
    fn value(&mut self, depth: usize) -> Option<Json> {
        self.values += 1;
        if depth > MAX_DEPTH || self.values > MAX_VALUES {
            return None;
        }
        self.skip_blank()?;
        match self.rest.chars().next()? {
            '"' => self.string().map(Json::Text),
            '[' => self.items(']', |reader| reader.value(depth + 1)).map(Json::List),
            '{' => self
                .items('}', |reader| {
                    let name = reader.string()?;
                    reader.skip_blank()?;
                    reader.take(':')?;
                    Some((name, reader.value(depth + 1)?))
                })
                .map(Json::Object),
            _ => self.word(),
        }
    }

    /// What `one` reads, between commas, up to `end`; the opening bracket is next.
    fn items<T>(&mut self, end: char, one: impl Fn(&mut Self) -> Option<T>) -> Option<Vec<T>> {
        self.advance(1);
        let mut items = Vec::new();
        loop {
            self.skip_blank()?;
            if self.take(end).is_some() {
                return Some(items);
            }
            items.push(one(self)?);
            self.skip_blank()?;
            if self.take(',').is_none() {
                self.take(end)?;
                return Some(items);
            }
        }
    }

    fn word(&mut self) -> Option<Json> {
        let is_word = |ch: char| ch.is_ascii_alphanumeric() || matches!(ch, '-' | '+' | '.');
        let len = self.rest.find(|ch| !is_word(ch)).unwrap_or(self.rest.len());
        self.advance(len);
        (len > 0).then_some(Json::Other)
    }

    fn string(&mut self) -> Option<String> {
        self.take('"')?;
        let mut out = String::new();
        let mut chars = self.rest.char_indices();
        while let Some((at, ch)) = chars.next() {
            match ch {
                '"' => {
                    self.advance(at + 1);
                    return Some(out);
                }
                '\\' => match chars.next()?.1 {
                    'n' | 'r' | 't' | 'b' | 'f' => out.push(' '),
                    'u' => {
                        let digits: String = chars.by_ref().take(4).map(|(_, ch)| ch).collect();
                        let code = u32::from_str_radix(&digits, 16).ok()?;
                        // Half of a surrogate pair: only a name can hold one.
                        out.push(char::from_u32(code).unwrap_or(char::REPLACEMENT_CHARACTER));
                    }
                    other => out.push(other),
                },
                ch if ch.is_control() => return None,
                ch => out.push(ch),
            }
        }
        None
    }

    fn skip_blank(&mut self) -> Option<()> {
        loop {
            self.rest = self.rest.trim_start();
            if self.rest.starts_with("//") {
                self.advance(self.rest.find('\n').unwrap_or(self.rest.len()));
            } else if self.rest.starts_with("/*") {
                self.advance(self.rest.find("*/")? + 2);
            } else {
                return Some(());
            }
        }
    }

    fn take(&mut self, ch: char) -> Option<()> {
        self.rest = self.rest.strip_prefix(ch)?;
        Some(())
    }

    fn advance(&mut self, bytes: usize) {
        self.rest = self.rest.get(bytes..).unwrap_or_default();
    }
}
