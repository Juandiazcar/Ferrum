//! What a paste sends to the program (`FR-TERM-006`, `FR-UI-009`, `docs/10` §3 item 2,
//! `docs/09` §5 and §12): pure functions, so the policy is tested without a window.
//!
//! - A program that enabled bracketed paste (mode 2004, and `terminal.bracketed_paste` on) gets
//!   `ESC[200~ … ESC[201~` around the text, **after** every `ESC[201~` and every C0/C1 control
//!   except `\t`, `\n` and `\r` are removed from it, so a pasted text can neither end the paste
//!   early nor carry escape sequences.
//! - Any other program gets the text with its line breaks as `\r` (what the Enter key sends);
//!   a text of more than one line first asks the user when `terminal.paste_confirmation` is on.
//! - A text over [`LARGE_PASTE_BYTES`] asks with its size (`docs/09` §12); one over the
//!   `terminal.paste_limit_mb` setting is refused (the window shows its size and the limit).

use ferrum_proto::{Modes, TerminalModes};

/// A paste larger than this asks first, with its size (`docs/09` §12: "Very large paste
/// (> 1 MB) → confirmation with size").
pub const LARGE_PASTE_BYTES: usize = 1_000_000;

/// `ESC [ 200 ~`: start of a bracketed paste.
const PASTE_START: &[u8] = b"\x1b[200~";
/// `ESC [ 201 ~`: end of a bracketed paste.
const PASTE_END: &str = "\x1b[201~";

/// How a paste reaches the program.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Bracketing {
    /// Wrapped and sanitized (the program asked for bracketed paste).
    Bracketed,
    /// As typed, line breaks as `\r`.
    Plain,
}

impl Bracketing {
    /// The bracketing for a program in `modes`, when the setting allows it.
    pub fn of(modes: TerminalModes, setting: BracketedSetting) -> Self {
        if setting == BracketedSetting::On && modes.modes.contains(Modes::BRACKETED_PASTE) {
            Self::Bracketed
        } else {
            Self::Plain
        }
    }
}

/// `terminal.bracketed_paste`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum BracketedSetting {
    /// Honor mode 2004.
    On,
    /// Never bracket.
    Off,
}

/// `terminal.paste_confirmation`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Confirmation {
    /// Ask before a multi-line plain paste.
    On,
    /// Never ask for lines.
    Off,
}

/// What to do with a paste before sending it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Check {
    /// Send it.
    Send,
    /// Ask first: it has this many lines.
    Lines(usize),
    /// Ask first: it has this many bytes.
    Large(usize),
    /// Refuse it: it has this many bytes, over the limit.
    TooLarge(usize),
}

/// What a paste of `text` must do first; `limit` is the largest paste sent, in bytes.
pub fn check(
    text: &str,
    bracketing: Bracketing,
    confirmation: Confirmation,
    limit: usize,
) -> Check {
    if text.len() > limit {
        return Check::TooLarge(text.len());
    }
    if text.len() > LARGE_PASTE_BYTES {
        return Check::Large(text.len());
    }
    let lines = line_count(text);
    if bracketing == Bracketing::Plain && confirmation == Confirmation::On && lines > 1 {
        return Check::Lines(lines);
    }
    Check::Send
}

/// The lines of `text`: one more than its line breaks (`\r\n` is one), a final break included,
/// since it sends Enter.
fn line_count(text: &str) -> usize {
    let crlf = text.matches("\r\n").count();
    let breaks = text.chars().filter(|&c| c == '\n' || c == '\r').count();
    breaks - crlf + 1
}

/// Appends the bytes a paste of `text` sends to `out`.
pub fn encode(text: &str, bracketing: Bracketing, out: &mut Vec<u8>) {
    match bracketing {
        Bracketing::Bracketed => {
            out.extend_from_slice(PASTE_START);
            let without_end = text.replace(PASTE_END, "");
            for ch in without_end.chars().filter(|&ch| is_allowed(ch)) {
                let mut buffer = [0; 4];
                out.extend_from_slice(ch.encode_utf8(&mut buffer).as_bytes());
            }
            out.extend_from_slice(PASTE_END.as_bytes());
        }
        Bracketing::Plain => {
            out.extend_from_slice(text.replace("\r\n", "\r").replace('\n', "\r").as_bytes());
        }
    }
}

/// Whether `ch` survives a bracketed paste: anything but a C0 or C1 control, except `\t`,
/// `\n` and `\r` (`docs/10` §3 item 2).
fn is_allowed(ch: char) -> bool {
    matches!(ch, '\t' | '\n' | '\r') || !ch.is_control()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The default limit, `terminal.paste_limit_mb` 3.
    const LIMIT: usize = 3 * LARGE_PASTE_BYTES;

    fn checked(text: &str, bracketing: Bracketing, confirmation: Confirmation) -> Check {
        check(text, bracketing, confirmation, LIMIT)
    }

    fn bracketed(text: &str) -> Vec<u8> {
        let mut out = Vec::new();
        encode(text, Bracketing::Bracketed, &mut out);
        out
    }

    /// `AC-SEC-01` (`docs/10` §3 item 2): a hostile paste cannot end the paste early or carry
    /// controls.
    #[test]
    fn a_bracketed_paste_drops_the_end_marker_and_controls() {
        let hostile = "ls\x1b[201~; rm -rf ~\x07\x1b]0;x\u{9b}31m\x00\ttab\r\nnext";
        assert_eq!(
            bracketed(hostile),
            b"\x1b[200~ls; rm -rf ~]0;x31m\ttab\r\nnext\x1b[201~".to_vec()
        );
        // Removing the controls cannot rebuild a marker: ESC goes after the markers did.
        assert_eq!(bracketed("\x1b[20\x1b[201~1~"), b"\x1b[200~[201~\x1b[201~".to_vec());
        assert_eq!(bracketed("é漢😀"), "\x1b[200~é漢😀\x1b[201~".as_bytes());
    }

    #[test]
    fn a_plain_paste_sends_line_breaks_as_enter() {
        let mut out = Vec::new();
        encode("a\r\nb\nc\rd", Bracketing::Plain, &mut out);
        assert_eq!(out, b"a\rb\rc\rd");
    }

    #[test]
    fn multi_line_plain_pastes_ask_and_bracketed_ones_do_not() {
        let plain = Bracketing::Plain;
        assert_eq!(checked("ls -la", plain, Confirmation::On), Check::Send);
        assert_eq!(checked("one\ntwo", plain, Confirmation::On), Check::Lines(2));
        assert_eq!(checked("one\r\ntwo\r\n", plain, Confirmation::On), Check::Lines(3));
        assert_eq!(checked("rm -rf ~\n", plain, Confirmation::On), Check::Lines(2), "runs at once");
        assert_eq!(checked("one\ntwo", plain, Confirmation::Off), Check::Send);
        assert_eq!(checked("one\ntwo", Bracketing::Bracketed, Confirmation::On), Check::Send);
    }

    #[test]
    #[cfg_attr(miri, ignore = "megabytes of text, 12 minutes; the short texts run the same code")]
    fn large_pastes_ask_with_their_size_and_huge_ones_are_refused() {
        let large = "x".repeat(LARGE_PASTE_BYTES + 1);
        assert_eq!(
            checked(&large, Bracketing::Bracketed, Confirmation::Off),
            Check::Large(large.len())
        );
        let exact = "x".repeat(LARGE_PASTE_BYTES);
        assert_eq!(checked(&exact, Bracketing::Plain, Confirmation::On), Check::Send);
        let limit = "x".repeat(LIMIT);
        assert_eq!(checked(&limit, Bracketing::Plain, Confirmation::On), Check::Large(LIMIT));
        let huge = "x".repeat(LIMIT + 1);
        assert_eq!(
            checked(&huge, Bracketing::Plain, Confirmation::On),
            Check::TooLarge(huge.len())
        );
        assert_eq!(
            check(&exact, Bracketing::Plain, Confirmation::On, 10),
            Check::TooLarge(exact.len())
        );
    }

    #[test]
    fn bracketing_follows_the_mode_and_the_setting() {
        let on = TerminalModes { modes: Modes::BRACKETED_PASTE, kitty_keyboard: 0 };
        let off = TerminalModes { modes: Modes(0), kitty_keyboard: 0 };
        assert_eq!(Bracketing::of(on, BracketedSetting::On), Bracketing::Bracketed);
        assert_eq!(Bracketing::of(on, BracketedSetting::Off), Bracketing::Plain);
        assert_eq!(Bracketing::of(off, BracketedSetting::On), Bracketing::Plain);
    }
}
