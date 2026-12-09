# ferrum-ui

**Responsibility:** minimal widget toolkit, layout engine, sidebar/titlebar/status bar, the
terminal pane, input mapping and theme application (`docs/02` §7).

**Status:** WP-08, built up across its stack of PRs. This version: geometry, the window layout
engine, the theme and the design tokens.

| | |
|---|---|
| Allowed internal dependencies | ferrum-render, ferrum-proto, ferrum-config, ferrum-project |
| Must never depend on | ferrum-daemon, ferrum-pty, winit, softbuffer |
| External dependencies | `thiserror` |
| `unsafe` | forbidden (`#![forbid(unsafe_code)]`) |

The crate is pure: it never opens a window, file or socket.

## Model

- **Geometry and layout** (`geometry`, `layout`): logical pixels times the window's scale factor
  and the UI scale setting give physical pixels; everything saturates (1×1 and huge windows).
  `WindowLayout::compute` splits the window into titlebar (36 px, 38 px on macOS, none with the
  native titlebar), status bar, sidebar (its width setting, or the 48 px rail) and terminal area
  (`docs/09` §1); `resize_edge` finds the 6 px edge and corner hit areas of a client-drawn window.
- **Theme** (`Theme`, `tokens`): resolved colors (the 256-color palette from the theme's 16 ANSI
  colors plus the xterm cube and gray ramp; the chrome colors) and the design tokens of `docs/09`
  §9 (4 px spacing, 6 px radius, 11–18 px type scale, weights 400–800). The default theme, Ferrum
  Dark, is `assets/themes/ferrum-dark.toml`, compiled in.

## Tests

Unit tests in every module (layout of the reference window, HiDPI, 1×1 windows, resize edges;
the theme's design tokens and the xterm palette).

The authoritative edge table is `docs/spec/docs/04-repository-structure.md` §2, enforced by
`cargo xtask check-deps` from `xtask/deps-rules.toml`.
