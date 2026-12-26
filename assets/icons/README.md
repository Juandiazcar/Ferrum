# assets/icons

Application icons in every size and format plus the UI glyph set. The brand source icons already live in `assets/brand/` (SVG and PNG); they are not moved. `cargo xtask dist` makes the `.icns` and `.ico` from them, so neither is in the repository.

The UI glyph set (window controls, disclosure arrows, status dots, the app mark) is drawn in code
on the pixel grid by `ferrum-ui` (`src/icons.rs`, WP-08): crisp at every scale, and no glyph
outside the embedded font's subset is needed (a missing one would start a system font scan,
`docs/07` §5). The branch symbol is the powerline glyph U+E0A0 of the embedded font.
