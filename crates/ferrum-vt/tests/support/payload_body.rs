//! The body of the `payload` fuzz target (`docs/08` §2: "OSC/kitty/sixel payloads"), shared with
//! `tests/fuzz_seeds.rs`. The wrapping of a sequence is given, so every input is spent on what is
//! inside: the first byte names the kind of sequence, the second the read size, the rest is the
//! payload. Kinds with text payloads take several of them, separated by NUL (chunked images,
//! delete after place); the pixels and files of the binary kinds are sent in base64.

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use ferrum_scrollback::{Scrollback, ScrollbackConfig};
use ferrum_vt::{ImageRoom, NullSink, Size, Terminal};

const ST: &[u8] = b"\x1b\\";
/// How a payload is sent: what goes before it, and whether it is binary.
const KINDS: &[(&[u8], bool)] = &[
    (b"\x1b]", false),                      // any OSC
    (b"\x1b_G", false),                     // a kitty command, its keys included
    (b"\x1bP", false),                      // any DCS: DECRQSS, XTGETTCAP, sixel parameters
    (b"\x1bPq", false),                     // sixel data
    (b"\x1b_Ga=T,f=100;", true),            // a PNG
    (b"\x1b_Ga=T,f=32,o=z,s=4,v=4;", true), // compressed pixels
    (b"\x1b]1337;File=inline=1:", true),    // a file of iTerm2
    (b"\x1b]52;c;", true),                  // a clipboard
];

/// The bytes a program would write for `payload`.
fn sequences((intro, is_binary): (&[u8], bool), payload: &[u8]) -> Vec<u8> {
    if is_binary {
        return [intro, STANDARD.encode(payload).as_bytes(), ST].concat();
    }
    payload.split(|&byte| byte == 0).flat_map(|part| [intro, part, ST].concat()).collect()
}

/// Runs one fuzz input.
pub(crate) fn run(input: &[u8]) {
    let [kind, read, payload @ ..] = input else { return };
    let Some(&kind) = KINDS.get(usize::from(*kind) % KINDS.len()) else { return };
    let bytes = sequences(kind, payload);
    let config = ScrollbackConfig::new(300, 1_024).unwrap_or_default();
    let mut term = Terminal::new(Size::new(20, 5), Scrollback::new(config), NullSink);
    term.set_image_room(&ImageRoom::new(256 * 1_024));
    for chunk in bytes.chunks(1 + usize::from(*read)) {
        term.parse(chunk);
    }
    // What the sequences left behind goes through the paths that move or drop it.
    term.parse(b"text\r\n\n\n\n\n\n");
    term.resize(Size::new(9, 3)).ok();
    term.parse(b"\x1b[?1049h\x1b[2J\x1b[?1049l\x1b[3J");
    std::hint::black_box((term.dump(), term.logical_text(), term.image_placements().len()));
}
