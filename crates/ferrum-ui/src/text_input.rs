//! The one-line text input widget (`docs/02` §7): editing, selection, clipboard, IME preedit and
//! a single level of undo. Renames, the palette and settings fields use it (WP-09, WP-13).
//!
//! The widget owns no clipboard: copy and cut return the text ([`TextOutcome::Copy`]), and a
//! paste shortcut asks the caller for the clipboard ([`TextOutcome::PasteRequested`]), which
//! hands it back through [`TextInput::paste`].

mod cap;

use std::sync::atomic::{AtomicU64, Ordering};

pub use cap::Cap;

use crate::input::{Key, KeyEvent, KeyState, Modifiers, NamedKey};
use crate::layout::Platform;

/// An IME composition in progress, shown at the cursor and not yet part of the text.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Default)]
pub struct Preedit {
    /// The composed text.
    pub text: String,
    /// The input method's cursor inside it (byte range), if it reports one.
    pub cursor: Option<(usize, usize)>,
}

/// Which text input: unique in this process, so the clipboard, which can come seconds later, goes
/// to the input that asked for it and to no other.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub struct InputId(u64);

impl InputId {
    fn next() -> Self {
        static LAST: AtomicU64 = AtomicU64::new(0);
        Self(LAST.fetch_add(1, Ordering::Relaxed).wrapping_add(1))
    }
}

/// What a key did to the input.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum TextOutcome {
    /// Not handled (the caller may use the key).
    Ignored,
    /// Handled; the text or the cursor changed.
    Changed,
    /// Enter: accept the text.
    Submit,
    /// Escape: abandon the edit.
    Cancel,
    /// Copy or cut: put this text on the clipboard.
    Copy(String),
    /// Paste: call [`TextInput::paste`] of this input with the clipboard text.
    PasteRequested(InputId),
}

/// A one-line editable text.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Default)]
pub struct TextInput {
    id: InputId,
    text: String,
    /// Byte offset of the cursor (a character boundary).
    cursor: usize,
    /// The other end of the selection, when there is one.
    anchor: Option<usize>,
    preedit: Option<Preedit>,
    /// The text and cursor before the last change.
    undo: Option<(String, usize)>,
    /// How much text it may hold (the caller's validation cap).
    cap: Cap,
}

impl TextInput {
    /// An input holding `text`, the cursor at its end, at most `max_chars` characters.
    pub fn new(text: &str, max_chars: usize) -> Self {
        Self::with_cap(text, Cap::Chars(max_chars))
    }

    /// An input holding `text` (cut to `cap`), the cursor at its end.
    pub fn with_cap(text: &str, cap: Cap) -> Self {
        let clean: String = text.chars().filter(|ch| !ch.is_control()).collect();
        let text = cap.fitting("", &clean).to_owned();
        Self { id: InputId::next(), cursor: text.len(), text, cap, ..Self::default() }
    }

    /// Which input it is.
    pub fn id(&self) -> InputId {
        self.id
    }

    /// The text.
    pub fn text(&self) -> &str {
        &self.text
    }

    /// The cursor's byte offset.
    pub fn cursor(&self) -> usize {
        self.cursor
    }

    /// The selected byte range, if any.
    pub fn selection(&self) -> Option<(usize, usize)> {
        let anchor = self.anchor?;
        (anchor != self.cursor).then(|| (anchor.min(self.cursor), anchor.max(self.cursor)))
    }

    /// The IME composition in progress.
    pub fn preedit(&self) -> Option<&Preedit> {
        self.preedit.as_ref()
    }

    /// Handles a key press. `platform` picks the clipboard modifier (Cmd on macOS, Ctrl
    /// elsewhere).
    pub fn handle_key(&mut self, event: &KeyEvent<'_>, platform: Platform) -> TextOutcome {
        if event.state == KeyState::Released || self.preedit.is_some() {
            return TextOutcome::Ignored;
        }
        let shortcut = match platform {
            Platform::Mac => Modifiers::SUPER,
            Platform::Other => Modifiers::CTRL,
        };
        let mods = event.modifiers;
        if mods.without(Modifiers::SHIFT) == shortcut
            && let Key::Char(ch) = event.key
        {
            return self.shortcut(ch);
        }
        let movement =
            if mods.contains(Modifiers::SHIFT) { Movement::Select } else { Movement::Move };
        let step = if mods.contains(Modifiers::CTRL) || mods.contains(Modifiers::ALT) {
            Step::Word
        } else {
            Step::Char
        };
        match event.key {
            Key::Named(named) => self.named(named, movement, step),
            Key::Char(_) => match event.printable_text() {
                Some(text)
                    if !mods.contains(Modifiers::CTRL) && !mods.contains(Modifiers::SUPER) =>
                {
                    self.insert(text);
                    TextOutcome::Changed
                }
                _ => TextOutcome::Ignored,
            },
        }
    }

    fn shortcut(&mut self, ch: char) -> TextOutcome {
        match ch {
            'a' => {
                self.select_all();
                TextOutcome::Changed
            }
            'c' => self.selected_text().map_or(TextOutcome::Ignored, TextOutcome::Copy),
            'x' => match self.selected_text() {
                Some(text) => {
                    self.replace_selection("");
                    TextOutcome::Copy(text)
                }
                None => TextOutcome::Ignored,
            },
            'v' => TextOutcome::PasteRequested(self.id),
            'z' => {
                if let Some((text, cursor)) = self.undo.take() {
                    (self.text, self.cursor, self.anchor) = (text, cursor, None);
                }
                TextOutcome::Changed
            }
            _ => TextOutcome::Ignored,
        }
    }

    fn named(&mut self, key: NamedKey, movement: Movement, step: Step) -> TextOutcome {
        let target = match key {
            NamedKey::Enter => return TextOutcome::Submit,
            NamedKey::Escape => return TextOutcome::Cancel,
            NamedKey::Backspace | NamedKey::Delete => {
                if self.selection().is_none() {
                    let backward = key == NamedKey::Backspace;
                    let to = if backward { self.left(step) } else { self.right(step) };
                    self.anchor = Some(to);
                }
                self.replace_selection("");
                return TextOutcome::Changed;
            }
            NamedKey::Left => self.left(step),
            NamedKey::Right => self.right(step),
            NamedKey::Home | NamedKey::Up => 0,
            NamedKey::End | NamedKey::Down => self.text.len(),
            _ => return TextOutcome::Ignored,
        };
        match movement {
            Movement::Select => {
                self.anchor.get_or_insert(self.cursor);
            }
            Movement::Move => self.anchor = None,
        }
        self.cursor = target;
        TextOutcome::Changed
    }

    /// Selects the whole text.
    pub fn select_all(&mut self) {
        (self.anchor, self.cursor) = (Some(0), self.text.len());
    }

    /// Inserts pasted text in place of the selection; control characters (newlines included)
    /// become spaces, since the input holds one line.
    pub fn paste(&mut self, text: &str) {
        self.insert(&one_line(text));
    }

    /// The IME composition changed (`FR-UI-016`); an empty `text` ends it.
    pub fn set_preedit(&mut self, text: &str, cursor: Option<(usize, usize)>) {
        self.preedit = (!text.is_empty()).then(|| Preedit { text: text.to_owned(), cursor });
    }

    /// The IME committed `text`: it replaces the selection like typed text, control characters
    /// becoming spaces as in [`TextInput::paste`].
    pub fn commit(&mut self, text: &str) {
        self.preedit = None;
        self.insert(&one_line(text));
    }

    fn insert(&mut self, text: &str) {
        let (from, to) = self.selection().unwrap_or((self.cursor, self.cursor));
        let kept = format!(
            "{}{}",
            self.text.get(..from).unwrap_or_default(),
            self.text.get(to..).unwrap_or_default()
        );
        let allowed = self.cap.fitting(&kept, text).to_owned();
        self.replace_selection(&allowed);
    }

    fn replace_selection(&mut self, with: &str) {
        let (from, to) = self.selection().unwrap_or((self.cursor, self.cursor));
        if from == to && with.is_empty() {
            self.anchor = None;
            return;
        }
        // INVARIANT: every offset comes from `char_indices`/`len_utf8` steps, so it is a character
        // boundary; a stale one is refused rather than allowed to panic.
        let (Some(head), Some(tail)) = (self.text.get(..from), self.text.get(to..)) else {
            self.anchor = None;
            return;
        };
        let replaced = format!("{head}{with}{tail}");
        self.undo = Some((std::mem::replace(&mut self.text, replaced), self.cursor));
        self.cursor = from + with.len();
        self.anchor = None;
    }

    fn selected_text(&self) -> Option<String> {
        let (from, to) = self.selection()?;
        self.text.get(from..to).map(str::to_owned)
    }

    /// The boundary left of the cursor: one character, or the start of the word.
    fn left(&self, step: Step) -> usize {
        let before = self.text.get(..self.cursor).unwrap_or_default();
        let mut chars = before.char_indices().rev();
        match step {
            Step::Char => chars.next().map_or(0, |(at, _)| at),
            Step::Word => {
                let mut start = before.len();
                let mut chars = chars.skip_while(|(_, ch)| ch.is_whitespace());
                for (at, ch) in chars.by_ref() {
                    if ch.is_whitespace() {
                        break;
                    }
                    start = at;
                }
                if before.trim_end().is_empty() { 0 } else { start }
            }
        }
    }

    /// The boundary right of the cursor: one character, or the end of the word.
    fn right(&self, step: Step) -> usize {
        let after = self.text.get(self.cursor..).unwrap_or_default();
        let advance = match step {
            Step::Char => after.chars().next().map_or(0, char::len_utf8),
            Step::Word => after
                .char_indices()
                .skip_while(|(_, ch)| ch.is_whitespace())
                .find(|(_, ch)| ch.is_whitespace())
                .map_or(after.len(), |(at, _)| at),
        };
        self.cursor + advance
    }
}

/// How far a movement or deletion goes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Step {
    /// One character.
    Char,
    /// To the next word boundary (Ctrl or Alt held).
    Word,
}

/// Whether a movement moves the cursor alone or extends the selection (Shift held).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Movement {
    /// Move, dropping the selection.
    Move,
    /// Extend the selection.
    Select,
}

/// `text` on one line: control characters (newlines included) become spaces.
fn one_line(text: &str) -> String {
    text.chars().map(|ch| if ch.is_control() { ' ' } else { ch }).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn named(input: &mut TextInput, key: NamedKey, mods: Modifiers) -> TextOutcome {
        input.handle_key(&KeyEvent::press(Key::Named(key), mods), Platform::Other)
    }

    fn type_text(input: &mut TextInput, text: &str) {
        for ch in text.chars() {
            let mut buf = [0; 4];
            let typed = KeyEvent::typed(ch.encode_utf8(&mut buf), Modifiers::NONE);
            assert_eq!(input.handle_key(&typed, Platform::Other), TextOutcome::Changed);
        }
    }

    fn shortcut(input: &mut TextInput, ch: char, platform: Platform) -> TextOutcome {
        let mods = if platform == Platform::Mac { Modifiers::SUPER } else { Modifiers::CTRL };
        input.handle_key(&KeyEvent::press(Key::Char(ch), mods), platform)
    }

    #[test]
    fn typing_editing_and_moving() {
        let mut input = TextInput::new("", 64);
        type_text(&mut input, "héllo world");
        assert_eq!(input.text(), "héllo world");
        named(&mut input, NamedKey::Left, Modifiers::CTRL);
        assert_eq!(input.cursor(), "héllo ".len());
        named(&mut input, NamedKey::Backspace, Modifiers::NONE);
        assert_eq!(input.text(), "hélloworld");
        named(&mut input, NamedKey::Home, Modifiers::NONE);
        named(&mut input, NamedKey::Delete, Modifiers::NONE);
        assert_eq!(input.text(), "élloworld");
        named(&mut input, NamedKey::Right, Modifiers::NONE);
        assert_eq!(input.cursor(), "é".len());
        assert_eq!(named(&mut input, NamedKey::Enter, Modifiers::NONE), TextOutcome::Submit);
        assert_eq!(named(&mut input, NamedKey::Escape, Modifiers::NONE), TextOutcome::Cancel);
    }

    #[test]
    fn selection_clipboard_and_undo() {
        let mut input = TextInput::new("one two", 64);
        named(&mut input, NamedKey::Left, Modifiers::SHIFT.with(Modifiers::CTRL));
        assert_eq!(input.selection(), Some((4, 7)));
        assert_eq!(shortcut(&mut input, 'c', Platform::Other), TextOutcome::Copy("two".into()));
        assert_eq!(shortcut(&mut input, 'x', Platform::Mac), TextOutcome::Copy("two".into()));
        assert_eq!(input.text(), "one ");
        let paste = TextOutcome::PasteRequested(input.id());
        assert_eq!(shortcut(&mut input, 'v', Platform::Other), paste);
        input.paste("a\nb");
        assert_eq!(input.text(), "one a b");
        shortcut(&mut input, 'z', Platform::Other);
        assert_eq!(input.text(), "one ", "one level of undo");
        shortcut(&mut input, 'a', Platform::Other);
        assert_eq!(input.selection(), Some((0, 4)));
        type_text(&mut input, "x");
        assert_eq!(input.text(), "x");
    }

    #[test]
    fn ime_preedit_and_commit() {
        let mut input = TextInput::new("a", 64);
        input.set_preedit("にほ", Some((3, 3)));
        assert_eq!(input.preedit().map(|p| p.text.as_str()), Some("にほ"));
        assert_eq!(input.text(), "a", "preedit is not part of the text");
        let typed = KeyEvent::typed("z", Modifiers::NONE);
        assert_eq!(input.handle_key(&typed, Platform::Other), TextOutcome::Ignored);
        input.commit("日本");
        assert!(input.preedit().is_none());
        assert_eq!(input.text(), "a日本");
        input.set_preedit("x", None);
        input.set_preedit("", None);
        assert!(input.preedit().is_none());
    }

    #[test]
    fn wide_spaces_never_split_a_character() {
        for space in ['\u{3000}', '\u{a0}', '\u{2003}'] {
            let text = format!("a{space}b{space}c");
            let mut input = TextInput::new(&text, 64);
            named(&mut input, NamedKey::Left, Modifiers::CTRL);
            assert_eq!(&input.text()[input.cursor()..], "c", "{space:?}");
            named(&mut input, NamedKey::Backspace, Modifiers::CTRL);
            assert_eq!(input.text(), format!("a{space}c"));
            named(&mut input, NamedKey::Home, Modifiers::NONE);
            named(&mut input, NamedKey::Right, Modifiers::CTRL);
            assert_eq!(input.cursor(), 1);
            named(&mut input, NamedKey::Delete, Modifiers::CTRL);
            assert_eq!(input.text(), "a", "{space:?}");
            type_text(&mut input, "x");
            assert_eq!(input.text(), "ax");
        }
    }

    #[test]
    fn committed_text_stays_on_one_line() {
        let mut input = TextInput::new("", 64);
        input.commit("x\ny\u{7}");
        assert_eq!(input.text(), "x y ");
    }

    #[test]
    fn the_cap_holds_and_controls_are_dropped() {
        let mut input = TextInput::new("ab\u{7}cdef", 4);
        assert_eq!(input.text(), "abcd");
        type_text(&mut input, "z");
        assert_eq!(input.text(), "abcd");
        shortcut(&mut input, 'a', Platform::Other);
        input.paste("123456");
        assert_eq!(input.text(), "1234");
    }
}
