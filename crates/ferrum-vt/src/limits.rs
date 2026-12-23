//! Named limits of the terminal state (`docs/05` §1 rule 9: no magic numbers). Every one of them
//! bounds memory or work against hostile output (`docs/10` §3 items 9 and 11).

/// Bytes of the longest UTF-8 encoded scalar.
pub(crate) const MAX_UTF8_BYTES: usize = 4;
/// First printable ASCII byte (space).
pub(crate) const FIRST_PRINTABLE: u8 = 0x20;
/// Last printable ASCII byte (`~`).
pub(crate) const LAST_PRINTABLE: u8 = 0x7E;
/// Smallest grid dimension: a terminal of one cell is legal (`docs/05` §13 item 3).
pub const MIN_DIMENSION: u16 = 1;
/// Most columns a grid may have. A request above it is clamped: 1 024 x 512 cells of 16 bytes is
/// 8 MiB, the worst case a hostile resize can cost.
pub const MAX_COLS: u16 = 1_024;
/// Most rows a grid may have (see [`MAX_COLS`]).
pub const MAX_ROWS: u16 = 512;
/// Default grid width when a caller has no better value.
pub const DEFAULT_COLS: u16 = 80;
/// Default grid height when a caller has no better value.
pub const DEFAULT_ROWS: u16 = 24;

/// Largest OSC payload in bytes (`docs/10` §3 item 9: 1 MiB). Longer payloads are discarded.
pub const MAX_OSC_BYTES: usize = 1_024 * 1_024;
/// An OSC buffer larger than this is released after the sequence, so one big OSC 52 does not keep
/// a megabyte for the life of the session.
pub const OSC_BUFFER_KEEP_BYTES: usize = 4 * 1_024;
/// Most bytes of one escape sequence or string (CSI, DCS, APC, PM, SOS) that `vte` may swallow
/// before the front end resets it (`docs/10` §3 item 9: an unterminated sequence never keeps
/// eating the output).
pub const MAX_SEQUENCE_BYTES: usize = MAX_OSC_BYTES;
/// Largest OSC 52 clipboard payload in bytes before decoding: 1 MB, decimal, exactly as
/// `docs/10` §3 item 4 says. It is below [`MAX_OSC_BYTES`], so the check is reachable.
pub const MAX_CLIPBOARD_BYTES: usize = 1_000_000;
/// Characters one base64 group takes.
pub const BASE64_GROUP_CHARS: usize = 4;
/// Bytes one base64 group encodes.
pub const BASE64_GROUP_BYTES: usize = 3;
/// Bytes of clipboard text one OSC 52 reply may carry: the largest text whose base64 form still
/// fits in [`MAX_CLIPBOARD_BYTES`] (base64 turns 3 bytes into 4).
pub const MAX_CLIPBOARD_REPLY_BYTES: usize =
    MAX_CLIPBOARD_BYTES / BASE64_GROUP_CHARS * BASE64_GROUP_BYTES;
/// Most color queries (`?`) of one OSC 4 that are answered; the rest are ignored. The palette has
/// 256 entries, so a legitimate "query everything" still fits (`docs/10` §3 items 3 and 11).
pub const MAX_COLOR_QUERIES: usize = 256;
/// Largest title in bytes after sanitizing (`docs/10` §3 item 1).
pub const MAX_TITLE_BYTES: usize = 1_024;
/// Largest OSC 7 working-directory URI in bytes.
pub const MAX_CWD_BYTES: usize = 4_096;
/// Largest OSC 8 hyperlink URI in bytes; a longer one is ignored.
pub const MAX_URI_BYTES: usize = 4_096;
/// Largest OSC 8 `id=` value in bytes.
pub const MAX_LINK_ID_BYTES: usize = 256;
/// Most bytes of URIs and ids the hyperlink table holds in total (`docs/10` §3 item 11).
pub const MAX_LINK_TABLE_BYTES: usize = 256 * 1_024;
/// Bytes of a DCS string kept for the DECRQSS request; the rest is discarded unread.
pub const MAX_DCS_REQUEST_BYTES: usize = 8;
/// Parameters of one sequence (`docs/10` §3 item 9). Enforced by `vte`.
pub const MAX_PARAMS: usize = 32;

/// Most extra styles (hyperlink and underline color combinations) per session: they are carried
/// in 12 spare bits of the cell colors (`color.rs`).
pub const MAX_EXTRAS: usize = 4_095;
/// Most interned multi-scalar grapheme clusters per grid.
pub const MAX_GRAPHEMES: usize = 4_096;
/// Longest grapheme cluster kept, in bytes; a longer run of combining marks is cut.
pub const MAX_CLUSTER_BYTES: usize = 64;
/// Depth of the kitty keyboard protocol mode stack.
pub const KEYBOARD_STACK_DEPTH: usize = 16;
/// Tab stop distance after a reset.
pub const DEFAULT_TAB_WIDTH: u16 = 8;
/// Largest `REP`, `ICH`-style repeat count that is honored (a hostile `CSI 65535 b` is bounded by
/// the grid anyway; this bounds the work of `REP`).
pub const MAX_REPEAT: u16 = 8_192;
/// Work units (cells scanned, or 64-bit summary words OR-ed) that one refused entry pays for
/// after a sweep of the extras table or a compaction of the grapheme table: a table operation
/// that did `w` units and freed `f` entries is not repeated for `w / WORK_PER_REFUSAL - f`
/// refusals. 64 cells cost about as much as parsing one short escape sequence, so a hostile
/// stream that forces a full table to be swept again and again is slowed by a constant factor,
/// independent of the grid and history sizes, while legitimate reuse is rarely refused.
pub const WORK_PER_REFUSAL: usize = 64;

/// Most images a session keeps; the oldest one goes for a new one. Their pixels have a limit of
/// their own, in bytes ([`crate::Terminal::set_image_room`]).
pub const MAX_IMAGES: usize = 256;
/// Most appearances of images on one screen and its history: 72 bytes each, out of the room of the
/// images ([`crate::ImageRoom`]).
pub const MAX_PLACEMENTS: usize = 1_024;
/// Bytes all images take by default ([`crate::ImageRoom`]): half of the 3 MiB of the image cache
/// (`docs/03` §2), the other half being the UI's.
pub const DEFAULT_IMAGE_BYTES: usize = 3 * 512 * 1_024;
/// Most areas without an image that a transparent one leaves uncovered in the images below it.
/// Where the cells under it are more fragmented, erased parts of those images show again.
pub const MAX_HOLES: usize = 256;
/// Largest side of an image in pixels, as in kitty (`docs/10` §3 item 8: dimension caps).
pub const MAX_IMAGE_SIDE: u32 = 10_000;
/// Most pixels of an image: 64 megapixels (`docs/10` §3 item 8). They are decoded row by row and
/// scaled down, never held.
pub const MAX_IMAGE_PIXELS: u64 = 64_000_000;
/// Work that commands for images may ask of one step of the parser, a unit being about that of a
/// line feed: half a millisecond.
pub const MAX_IMAGE_WORK: usize = 16 * 1_024;
/// Most bytes the PNG decoder may allocate for the chunks of a file: a row of the widest image and
/// its palette.
pub const MAX_PNG_CHUNK_BYTES: usize = 64 * 1_024;
/// Color registers of a sixel image, as many as xterm has. Data for a higher one is an error of the
/// program: the number wraps around, as in the VT340.
pub const SIXEL_COLORS: usize = 256;
/// Most pixels a sixel image may paint, repeats and overwritten ones included: twice the largest
/// image. `!9999~` costs six bytes and paints 60 000 pixels.
pub const MAX_SIXEL_WORK: u64 = 2 * MAX_IMAGE_PIXELS;
