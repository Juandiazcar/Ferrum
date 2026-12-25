//! Platform-neutral key events: `ferrum-app` converts the windowing system's events into these, so
//! the encoders are tested without a window (`docs/04` §2: `ferrum-ui` never depends on `winit`).

/// Held modifier keys.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub struct Modifiers(u8);

impl Modifiers {
    /// None held.
    pub const NONE: Self = Self(0);
    /// Shift.
    pub const SHIFT: Self = Self(1);
    /// Alt (Option on macOS when it acts as Alt).
    pub const ALT: Self = Self(1 << 1);
    /// Ctrl.
    pub const CTRL: Self = Self(1 << 2);
    /// Super (Cmd on macOS, the Windows key).
    pub const SUPER: Self = Self(1 << 3);
    /// Caps Lock is on ([`KeyEvent::locks`] only).
    pub const CAPS_LOCK: Self = Self(1 << 6);
    /// Num Lock is on ([`KeyEvent::locks`] only).
    pub const NUM_LOCK: Self = Self(1 << 7);

    /// These modifiers plus `other`.
    #[must_use]
    pub const fn with(self, other: Self) -> Self {
        Self(self.0 | other.0)
    }

    /// These modifiers without `other`.
    #[must_use]
    pub const fn without(self, other: Self) -> Self {
        Self(self.0 & !other.0)
    }

    /// Whether every modifier of `other` is held.
    pub const fn contains(self, other: Self) -> bool {
        self.0 & other.0 == other.0
    }

    /// Whether none is held.
    pub const fn is_empty(self) -> bool {
        self.0 == 0
    }

    /// The bits shift 1, alt 2, ctrl 4, super 8, caps lock 64, num lock 128: the xterm and kitty
    /// modifier bits.
    pub const fn bits(self) -> u8 {
        self.0
    }

    /// The modifier parameter xterm and kitty send: one plus the bits (1 is "no modifier").
    pub fn param(self) -> u32 {
        u32::from(self.0) + 1
    }
}

/// Most function keys there are: F1–F35, as the kitty keyboard protocol numbers them (its
/// functional key table) and as `keybindings.toml` accepts them.
pub const MAX_F: u8 = 35;

/// A key that does not produce text by itself.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum NamedKey {
    /// Enter (Return).
    Enter,
    /// Tab.
    Tab,
    /// Backspace.
    Backspace,
    /// Escape.
    Escape,
    /// Insert.
    Insert,
    /// Delete (forward).
    Delete,
    /// The keypad's 5 without Num Lock (Begin, Clear on some platforms).
    Begin,
    /// Home.
    Home,
    /// End.
    End,
    /// Page up.
    PageUp,
    /// Page down.
    PageDown,
    /// Arrow up.
    Up,
    /// Arrow down.
    Down,
    /// Arrow left.
    Left,
    /// Arrow right.
    Right,
    /// Function key 1 to [`MAX_F`].
    F(u8),
    /// Caps lock.
    CapsLock,
    /// Scroll lock.
    ScrollLock,
    /// Num lock.
    NumLock,
    /// Print screen.
    PrintScreen,
    /// Pause.
    Pause,
    /// Context menu.
    Menu,
    /// A Shift key.
    Shift,
    /// A Ctrl key.
    Control,
    /// An Alt key.
    Alt,
    /// A Super key.
    Super,
    /// A Hyper key (X11 and Wayland).
    Hyper,
    /// A Meta key (X11 and Wayland).
    Meta,
    /// `AltGr` (ISO level 3 shift).
    AltGraph,
    /// A media or volume key.
    Media(MediaKey),
}

impl NamedKey {
    /// Whether it is a modifier or lock key, which does nothing by itself.
    pub const fn is_modifier(self) -> bool {
        matches!(
            self,
            Self::Shift
                | Self::Control
                | Self::Alt
                | Self::Super
                | Self::Hyper
                | Self::Meta
                | Self::AltGraph
                | Self::CapsLock
                | Self::NumLock
                | Self::ScrollLock
        )
    }
}

/// The media and volume keys, in the order of kitty's functional key table.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[allow(missing_docs, reason = "each name is the key's own")]
pub enum MediaKey {
    Play,
    Pause,
    PlayPause,
    Reverse,
    Stop,
    FastForward,
    Rewind,
    TrackNext,
    TrackPrevious,
    Record,
    LowerVolume,
    RaiseVolume,
    MuteVolume,
}

/// The key pressed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Key {
    /// A key that types a character, as the character without modifiers (lowercase `a` for the
    /// A key with or without Shift; `' '` for the space bar).
    Char(char),
    /// A key without text.
    Named(NamedKey),
}

/// Press, auto-repeat or release.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum KeyState {
    /// First press.
    Pressed,
    /// Auto-repeat while held.
    Repeated,
    /// Release.
    Released,
}

/// Where the key is on the keyboard.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum KeyLocation {
    /// The main block.
    #[default]
    Standard,
    /// The left copy of a doubled key (Shift, Ctrl, Alt, Super).
    Left,
    /// The right copy.
    Right,
    /// The numeric keypad.
    Numpad,
}

/// One key event.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct KeyEvent<'a> {
    /// The key.
    pub key: Key,
    /// Modifiers held.
    pub modifiers: Modifiers,
    /// The locks that are on ([`Modifiers::CAPS_LOCK`], [`Modifiers::NUM_LOCK`]). Apart from
    /// `modifiers`, so no shortcut depends on them.
    pub locks: Modifiers,
    /// Press, repeat or release.
    pub state: KeyState,
    /// Location.
    pub location: KeyLocation,
    /// The text the key types with the current layout, Shift (and composing Option) applied, Ctrl
    /// not applied; `None` for keys without text.
    pub text: Option<&'a str>,
    /// The key of the US layout at the same position, when the layout differs (kitty's base
    /// layout key).
    pub base: Option<char>,
}

impl<'a> KeyEvent<'a> {
    /// A press of `key` with `modifiers` and no text (tests and synthesized keys).
    pub const fn press(key: Key, modifiers: Modifiers) -> Self {
        Self {
            key,
            modifiers,
            locks: Modifiers::NONE,
            state: KeyState::Pressed,
            location: KeyLocation::Standard,
            text: None,
            base: None,
        }
    }

    /// A press of a key that types `text`.
    pub fn typed(text: &'a str, modifiers: Modifiers) -> Self {
        let ch = text.chars().next().map_or(' ', |ch| ch.to_lowercase().next().unwrap_or(ch));
        Self { text: Some(text), ..Self::press(Key::Char(ch), modifiers) }
    }

    /// The text, if it is printable (not a control character).
    pub(crate) fn printable_text(&self) -> Option<&'a str> {
        self.text.filter(|text| !text.is_empty() && !text.chars().any(char::is_control))
    }
}
