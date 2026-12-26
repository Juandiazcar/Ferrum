# Third-party content

Code, fonts and data that Ferrum ships or tests with and did not write (`docs/10` §6). Rust
dependencies are tracked by `Cargo.lock`, `cargo deny` and `docs/spec/docs/07-tech-stack-and-versions.md`.
Each package of Ferrum has beside this file the license of its font, `OFL.txt`, and those of the crates in its
programs, `LICENSES-CRATES.txt` (`cargo xtask dist licenses`).

## Fonts

| File | What | License | Source | sha256 |
|---|---|---|---|---|
| `assets/fonts/JetBrainsMono-wght-subset.ttf` | JetBrains Mono 2.304 variable, subset (embedded default font) | SIL OFL 1.1 (`assets/fonts/OFL.txt`) | `https://github.com/JetBrains/JetBrainsMono/releases/download/v2.304/JetBrainsMono-2.304.zip`, `fonts/variable/JetBrainsMono[wght].ttf` (sha256 `662a196d58f1183bf2d77428b6d5283fe3f45161ab021bea4036bc98e5cac016`) | `901eebf4aef4c5dff67831227fa6dd3fadcf164fa75ddc2677d39d89db6fa463` |
| `fixtures/fonts/FerrumTestGreek.ttf` | JetBrains Mono 2.304 Regular, Greek subset, renamed (tests only) | SIL OFL 1.1 (`fixtures/fonts/OFL-JetBrainsMono.txt`) | same zip, `fonts/ttf/JetBrainsMono-Regular.ttf` (sha256 `a0bf60ef0f83c5ed4d7a75d45838548b1f6873372dfac88f71804491898d138f`) | `c1bda9413733e154c3e150fec96826495973629c3b0332745afadb9bd982f720` |
| `fixtures/fonts/FerrumTestCyrillic.ttf` | JetBrains Mono 2.304 Regular, Cyrillic subset, renamed (tests only) | SIL OFL 1.1 (`fixtures/fonts/OFL-JetBrainsMono.txt`) | same file | `320a0f0be1a342b6a5ad96ce360a282b1176594e7b660b77d21cb7032da4f9e0` |
| `fixtures/fonts/NotoColorEmoji-subset.ttf` | Noto Color Emoji, subset (tests only) | SIL OFL 1.1 (`fixtures/fonts/OFL-NotoColorEmoji.txt`) | `https://raw.githubusercontent.com/googlefonts/noto-emoji/v2026-09-24-unicode18_0/2D/fonts/NotoColorEmoji.ttf` (sha256 `15671215ab769fdc7162a045d56fd7d7e477c51b04e6b3c761d914d8fdd6cc44`) | `cd257420b8f1bd348384dc855e3b5ae271fa6ddbe55b4a52905c34a02628361c` |

The subset commands are in `assets/fonts/README.md` and `fixtures/fonts/README.md`.

## Themes

The terminal colors of these built-in themes (`assets/themes/`) are the palettes their authors
publish; the `[ui]` colors are Ferrum's. Licenses read in the sources on 2026-12-23.

| File | Palette | License | Source |
|---|---|---|---|
| `solarized-dark.toml` | Solarized, © 2011 Ethan Schoonover | MIT | `https://github.com/altercation/solarized` |
| `gruvbox-dark.toml` | gruvbox, Pavel Pertsev | MIT/X11 | `https://github.com/morhetz/gruvbox` |
| `nord.toml` | Nord, © 2016-present Sven Greb | MIT | `https://github.com/nordtheme/nord` (terminal colors: `nordtheme/alacritty`) |
| `dracula.toml` | Dracula, © 2023 Dracula Theme | MIT | `https://github.com/dracula/dracula-theme` (terminal colors: `dracula/alacritty`) |
| `catppuccin-mocha.toml` | Catppuccin Mocha, © 2021 Catppuccin | MIT | `https://github.com/catppuccin/catppuccin` (terminal colors: `catppuccin/alacritty`) |
| `tokyo-night.toml` | Tokyo Night, © 2018-present Enkia | MIT | `https://github.com/enkia/tokyo-night-vscode-theme` |
| `one-dark.toml` | One Dark, © 2016 GitHub Inc. | MIT | `https://github.com/atom/one-dark-syntax` |

The MIT license of each palette, with the copyright line above:

> Permission is hereby granted, free of charge, to any person obtaining a copy of this software and
> associated documentation files (the "Software"), to deal in the Software without restriction,
> including without limitation the rights to use, copy, modify, merge, publish, distribute,
> sublicense, and/or sell copies of the Software, and to permit persons to whom the Software is
> furnished to do so, subject to the following conditions:
>
> The above copyright notice and this permission notice shall be included in all copies or
> substantial portions of the Software.
>
> THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR IMPLIED, INCLUDING BUT
> NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY, FITNESS FOR A PARTICULAR PURPOSE AND
> NONINFRINGEMENT. IN NO EVENT SHALL THE AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM,
> DAMAGES OR OTHER LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM, OUT
> OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE SOFTWARE.

`fixtures/themes/` holds an invented theme written for the tests; nothing there is third party.

## Test data

- `fixtures/vt/`: Alacritty reference tests, see `fixtures/vt/THIRD_PARTY.md`.
- `fixtures/unicode/`: Unicode data files, Unicode License v3 (`fixtures/unicode/LICENSE-UNICODE.txt`).
