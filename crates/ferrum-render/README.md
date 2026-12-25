# ferrum-render

**Responsibility:** font loading, glyph cache and damage-limited CPU painting into a pixel buffer
(`docs/02` §6).

| | |
|---|---|
| Allowed internal dependencies | none (no windowing; takes plain values, not config types) |
| Must never depend on | winit, softbuffer, ferrum-config and any other ferrum crate |
| External dependencies | `swash` (shaping, rasterization), `fontdb` (system font discovery), `tiny-skia` (chrome tiles), `rustc-hash` (cache maps), `thiserror` |
| `unsafe` | allowed only in the blit kernels (`#![deny(unsafe_code)]` + one local `#[allow]`) |

## Public API

- `font::Fonts`: the primary family (`Family::Embedded`, the compiled-in JetBrains Mono subset
  of `assets/fonts`, or `Family::System(name)`) plus the system color emoji fonts
  (`docs/07` §5). `Fonts::cell_metrics(&FontSpec)` gives the `CellMetrics` grid.
- `font::SystemFonts::scan()`: discovers the installed fonts with `fontdb` (no fontconfig,
  `docs/11` §2). It reads every font file, so the caller runs it off the UI thread, and only when
  needed: `Glyphs::wants_system_fonts` turns true once a character the fonts lack was drawn
  without system fonts to search (`docs/07` §5, fonts scanned lazily).
  `SystemFonts::scan_dir(path)` scans one folder instead (the tests use it with the fixture
  fonts of `fixtures/fonts/`, never the runner's own fonts).
- `font::FontSpec`: logical size, scale factor (HiDPI, fractional included), line height and
  letter spacing, all plain values the UI takes from the settings.

- `Glyphs`: the `Fonts`, the glyph cache and the blit kernels. **One per process**: `docs/03`
  §2 budgets one glyph cache, so every window and pane shares the same `Glyphs` (WP-08 wires it).
  `Glyphs::draw_text(&mut Target, &TextRun)` draws a line on the cell grid (one cell per
  character, two for a wide glyph, none for a combining mark). `Glyphs::set_fonts` and
  `Glyphs::set_antialias` change what glyphs look like; `Glyphs::generation` changes with them,
  so painters repaint.
- `Glyphs::set_ligatures(families)` (`FR-TERM-019`, off by default): when the font in use is one of
  them, `paint::ligature` shapes runs of printable ASCII in one style and one pair of colors, up to
  64 cells. Every cell keeps its column and the cursor's cell shows its own character; letter
  spacing turns them off. What runs became is kept in a table of 1 024 places (200 KiB) taken from
  the glyph cache's cap; with ligatures off the table does not exist.
- `Painter::paint(&mut Glyphs, &mut Target, &Frame) -> &[Rect]`: paints one pane's `Grid` of
  `Row`s of `Cell`s (text or grapheme cluster, resolved colors, weight and slant, underline
  style and color, strikeout, overline, wide cells) with the `Overlay` (cursor: block,
  underline, bar, hollow, spanning both columns of a wide cell; linear or block selection).
  `Rows::highlights` colors runs of cells under the selection (search matches).
  `Rows::images` lends the pixels of the images on a row; a strip of each is scaled and blended
  under the backgrounds, under the text, on marked cells or over the text (`ImageLayer`).
  Each row has a content hash (cells, cluster text, highlights, images, the cursor and the
  selection with its colors); only rows whose hash differs from the frame the buffer holds (`Frame::buffer_age`,
  `softbuffer`'s `Buffer::age`, up to 16 frames back) are repainted. When the text scrolled, the
  rows that stay are moved in the buffer and only the new ones painted, unless something lies over
  them (`Frame::is_covered`). The dirty rectangles are returned for
  `present_with_damage`. Age 0, an age past the remembered frames, a new layout or a new
  `Glyphs::generation` repaint everything, padding included. Steady-state painting allocates
  nothing (`tests/alloc_paint.rs`).
- `chrome::Tile`: a rounded rectangle (fill, optional border) or a blurred shadow drawn once
  with `tiny-skia` at the smallest size that holds its corners, then composited at any size by
  nine-slicing (`Tile::draw`, `Shadow::draw`), with no `tiny-skia` call and no allocation per
  frame. A shadow past the top or left edge is clipped (`Shadow::bounds` is the damage). Radii,
  colors and blur are the caller's (theme tokens, `docs/09` §9).
- `Target`: the caller's `&mut [u32]` (`0x00RRGGBB`, the `softbuffer` buffer) with its size;
  `Rect`, `Rgb`.

System font files are memory-mapped by `fontdb` only while they are read; nothing is copied.
A character the primary face lacks is found through the fallback chain (generic monospace
families of `docs/11` §2, the emoji fonts, then any system face whose coverage may hold it; the
coverage of the system faces is read by the scan, off the UI thread) and memoized. Emoji
presentation follows Unicode `Emoji_Presentation` and VS15/VS16. At most 64 fallback faces stay
loaded; the least recently used is dropped, with its memo entries and cached glyphs.
Grapheme clusters of several characters (emoji sequences, combining marks) are shaped with
`swash` by the face of their first character and memoized (clusters up to 64 bytes).

Box drawing (U+2500–U+257F), block elements (U+2580–U+259F) and the powerline separators
(U+E0B0–U+E0B3) bypass the font: they are drawn on the cell's own pixel grid (light lines of the
font's underline thickness, heavy twice that), so lines meet exactly across cells; tests check
that every arm of every box-drawing character ends on the pixels of the matching straight line,
and complementary blocks tile at odd sizes. A wide cell's synthesized glyph covers both cells.

The glyph cache is a bounded LRU of grayscale coverage masks, per-channel LCD coverage (the LCD
text setting, `Glyphs::set_antialias`; only over an opaque `Backdrop`, grayscale otherwise) and premultiplied color images (`docs/02` §6), capped in
bytes by the caller (the glyph cache setting, default 3 MB; `Glyphs::set_cache_bytes` changes it); the cap counts pixels and the
cache's containers, and a glyph larger than the whole cache is drawn without being kept.
Blending uses SSE2 or AVX2 (detected at run time) on `x86_64` and NEON on `aarch64`; tests
check every kernel against the scalar one bit for bit.

## Tests and benches

- Golden images: `tests/golden.rs` paints small scenes with the embedded font at 13 px (text
  styles, decorations, cursor shapes, selection, box drawing, blocks, powerline, at 1× and 2×,
  LCD text, and the chrome tiles) and compares them with the `insta` binary snapshots in
  `fixtures/render/`, bit for bit (measured identical on the three OS). Not under Miri: the
  scenes exceed the nightly Miri budget (measurements in `tests/golden.rs`); the chrome tiles
  also cannot be built there (`tiny-skia` compares function pointers, which Miri makes
  unequal); their nine-slicing has tests with tiles of plain pixels that pass under Miri when
  run locally (the nightly job does not reach this crate yet).
- `tests/alloc_paint.rs` (`dhat`, `harness = false`): 0 allocations over 100 steady-state frames,
  with ligatures off and on.
- `tests/glyph_cache_memory.rs` (`dhat`, `harness = false`): the heap stays within the glyph
  cache cap.
- `benches/repaint.rs`: `render_repaint/dense_200x60`, `typical_200x60` (NFR-PERF-03, 13 px at
  scale 1, gated at 5 ms by `cargo xtask bench`), `dense_ligatures_200x60` (the same with
  ligatures on), `dense_ligatures_scrolled_200x60` (after 50 other screens), `dense_200x60_2x`
  (scale 2) and `damage_4_rows` (four changed rows).

The authoritative edge table is `docs/spec/docs/04-repository-structure.md` §2, enforced by
`cargo xtask check-deps` from `xtask/deps-rules.toml`.
