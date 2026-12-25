# ferrum-vt

**Responsibility:** the VT state machine on top of `vte`: grid, modes, charsets, SGR, OSC, DCS,
alternate screen, scroll regions, hyperlinks, shell marks, reflow with the scrollback, the
selection model, damage tracking and the event sink (`docs/02` §3).

**Status:** implemented (WP-02).

| | |
|---|---|
| Allowed internal dependencies | `ferrum-scrollback` |
| Must never depend on | `ferrum-daemon`, `ferrum-pty`, `ferrum-platform`, `ferrum-proto`, any OS or socket code |
| `unsafe` | forbidden (`#![forbid(unsafe_code)]`) |
| Dependencies | `vte` (parser only), `unicode-width`, `unicode-segmentation`, `bitflags`, `memchr`, `base64` (OSC 52, images), `png` and `flate2` (images), `rustc-hash`, `thiserror`, `tracing` |
| Dev-dependencies | `insta`, `proptest`, `dhat`, `criterion` |

## Model

- `Cell` is 16 bytes (`const` size assert). Colors are packed `u32`s whose six spare bits in each of
  `fg` and `bg` carry a 12-bit `ExtraId` (hyperlink and underline color, interned in `Extras`), so a
  scrollback `Style` of `(fg, bg, attrs)` needs no conversion. Multi-scalar clusters live in the
  per-grid `GraphemeTable` (compacted when full). Every width comes from `width.rs`.
- `Grid` is a ring of rows sized to the screen, with the cells of all rows in one block (ADR 0032).
  `Row` is a view of one row to read, `RowMut` one to write. A whole-screen scroll advances the ring
  start.
  Rows that scroll off the top of the primary screen are encoded into `ferrum_scrollback::Scrollback`
  (`codec.rs`); trailing blanks of a soft-wrapped row are kept with the internal `WRAP_PAD` style.
- `Terminal<S: EventSink>` owns the parser front end (`input.rs`), both screens, the scrollback and
  the sink. The alternate screen is allocated on entry and freed on exit.
- `input.rs` is the byte-stream front end: bulk printing of ASCII runs, capture of OSC strings with
  a 1 MiB cap (`vte` never sees an OSC), everything else through `vte` into `perform.rs`, `csi.rs`,
  `esc.rs`, `osc*.rs`, `dcs.rs`, `reports.rs`, `sgr.rs`, `dec_modes.rs`.
- Reflow (`reflow.rs`, `rewrap.rs`, `fill.rs`): a change of width pops the history oldest first,
  joins soft-wrapped rows, cuts them at the new width and pushes them back; the last rows become
  the screen and the cursor row keeps its place.
- Events (`Event`) borrow from the terminal and never allocate; replies for the PTY are fixed text
  plus terminal-owned numbers (`Event::Reply`).

- Images (`image/`, `images/`, WP-15): sixel, the kitty graphics protocol and iTerm2's `File=` and
  `MultipartFile=`. The
  terminal keeps where an image is (`Placement`, on a stable line, holding on to its line or its
  cells), never its pixels: `parse_step` pauses with `Pause::Image`, the owner runs the
  `ImageJob` in steps of bounded work on any thread, keeps the `Picture` and hands the result back
  (`image_decoded`). They are off until `set_image_room`, and nothing is allocated before the first
  one. Data being sent, sources, decoder buffers, pictures (`Album`) and the lists of images and
  placements (`image/records.rs`) take their part of one `ImageRoom`, shared by all terminals, before they are allocated (`tests/alloc_images.rs`); what does
  not fit once old pictures went is refused. Pixels over the room are averaged down while they are
  decoded, so a decompression bomb costs time, never memory. Work that a few bytes ask for (lines
  scrolled for an image, placements gone through) is counted, and ends the step (`Pause::Work`).

## Public API

| Item | Purpose |
|---|---|
| `Terminal::new(Size, Scrollback, sink)` | create a terminal |
| `parse(&[u8])` | feed program output (never panics, never fails) |
| `resize(Size)` | resize with reflow |
| `resize_until(Size, stop)` | the same, asking `stop` every 1 024 history rows; on a stop the rest of the history keeps its width until the next resize (`Reflowed::Interrupted`) |
| `reflow_until(stop)` | rewraps again at the current size (continues an interrupted reflow), margins and modes kept |
| `grid()`, `screen()`, `cursor()`, `modes()`, `scrollback()`, `palette()`, `extras()`, `title()`, `cwd()`, `keyboard_flags()`, `cursor_style()` | read the state |
| `take_pending_chunk()` / `install_sealed_chunk(SealedBlob)` | hand full history chunks to the worker between reads and put the sealed blobs back (`docs/02` §5, ADR 0028 decision 8) |
| `set_image_room`, `set_cell_size`, `take_image_job()` / `image_decoded(result)`, `image_placements()`, `image_version()`, `has_image`, `retain_images` | the images (above) |
| `damage()` / `take_damage()` | dirty rows since the last take |
| `select_word` (with the word characters of the setting), `select_logical_line` (up to a number of rows; a longer line is walked from the `CopySource`), `selection_text`, `selection_text_within` (cut at a byte cap, `Copied`), `copy_source` (a `CopySource` to copy from on another thread, one chunk read per copy; cancellable), `screen_line` | selection model (`Selection`, `Point`, `SelectionKind`) |
| `answer_clipboard_request`, `set_palette` | owner decisions fed back |
| `dump()`, `logical_text()` | text renderings for snapshots and diagnostics |
| `CellStyle::from_style` | decode a scrollback `Style` |
| `EventSink`, `Event`, `NullSink` | everything that is not grid state |

## Limits (`docs/10` §3 items 9 and 11, `limits.rs`)

32 parameters, values saturate at `u16::MAX`; OSC 1 MiB; title 1 024 bytes; OSC 52 payload 1 MB;
URI 4 096 bytes; 4 095 hyperlink/underline-color records and 256 KiB of URIs per session (ids no
row uses are released, `extras_sweep.rs`, from per-block summaries of the history,
`history_extras.rs`, never by reading it back); grapheme table 4 096 clusters per grid, clusters 64 bytes;
256 answered color queries per OSC 4; images (10 000 pixels a side, 64 megapixels, two
thirds of the room of data for one, 256 images, 1 024 placements), checked before anything is allocated; size 1 to 1 024 columns by 1 to 512 rows (`Terminal::resize`
returns the applied size); an unterminated OSC, DCS, APC, PM, SOS or CSI is reset after 1 MiB.

## Tests

`cargo test -p ferrum-vt`: unit tests, `tests/fixtures.rs` (every `fixtures/vt/<topic>/<case>.in`
against its insta snapshot; every sequence has a positive and a malformed case),
`tests/alacritty_ref.rs` (43 imported Alacritty reference tests), `tests/unicode_vectors.rs`,
`tests/reflow.rs` (AC-TERM-02 property), `tests/chunking.rs` (the state does not depend on how the
stream is cut), `tests/alloc_parse.rs` and `tests/alloc_extras.rs` (`dhat`: zero allocations in steady state; the first use of a new grapheme cluster or hyperlink allocates once, bounded by the table caps (`MAX_GRAPHEMES`, `MAX_EXTRAS`, `MAX_LINK_TABLE_BYTES`); a full extras table under a hostile SGR 58 / OSC 8 stream allocates nothing; with the scrollback push on and the history past its limit, full chunks sealed between 64 KiB reads as the daemon worker does),
`tests/strings.rs`, `tests/extras.rs`, `tests/fuzz_seeds.rs`. Fuzz: `crates/ferrum-vt/fuzz` (`cargo +nightly fuzz run parse`: whole streams; `payload`: what is inside OSC, kitty, sixel and iTerm2
sequences, images included). `tests/fuzz_seeds.rs` replays both committed corpora in the ordinary run. Benches:
`cargo bench -p ferrum-vt` or `cargo xtask bench`. Deviations from xterm: `docs/user/compat.md`.
