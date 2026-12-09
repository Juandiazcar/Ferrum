# ferrum-ui

**Responsibility:** minimal widget toolkit, layout engine, sidebar/titlebar/status bar, the
terminal pane, input mapping and theme application (`docs/02` §7).

**Status:** WP-08, built up across its stack of PRs. This version: geometry, the window layout
engine, the theme and the design tokens, the input encoding, the action system with the
keymap, the text input widget, and the terminal pane.

| | |
|---|---|
| Allowed internal dependencies | ferrum-render, ferrum-proto, ferrum-config, ferrum-project |
| Must never depend on | ferrum-daemon, ferrum-pty, winit, softbuffer |
| External dependencies | `thiserror`, `unicode-width` (the width of IME composition characters) |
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
- **Input** (`input`): platform-neutral key events; the legacy xterm encoding (application
  cursor and keypad modes, modifier parameters, Alt as ESC, Ctrl codes) and the kitty keyboard
  protocol (flags 1, 2, 4, 8, 16: disambiguate, event types, alternate keys, all keys as escapes,
  associated text) per the modes the daemon reports; mouse reports (X10, normal, button, any;
  legacy and SGR) and focus reports; alternate scroll.
- **Actions** (`Action`, `Command`, `COMMANDS`, `Keymap`): every user command of `docs/09` §7 with
  its `keybindings.toml` name, palette title and default chords per platform family (Ctrl+Shift
  on Linux/Windows, Cmd on macOS, `docs/11` §5); the user's bindings rebind or unbind. Widgets
  return `Action`s that `ferrum-app` interprets (command pattern).
- **Text input** (`TextInput`): one line with selection, clipboard (copy and cut return the text,
  paste asks the caller), single-level undo and IME preedit.
- **Terminal pane** (`terminal`): the viewport cache (the attached session's visible rows decoded
  into render cells, the scroll-back window of history rows, `Damage` scrolling), color
  resolution (palette, bold-is-bright, dim, inverse, hidden, reverse video), and the
  `TerminalView` widget (grid from the pane and the padding settings, key/mouse/wheel/focus/IME,
  hollow cursor when unfocused, the IME composition drawn over the cursor row, damage-limited
  painting through `ferrum-render`'s `Painter`).
- **Strings** (`strings`): every user-facing string, English (`docs/09` §11).

## Tests

Unit tests in every module (layout of the reference window, HiDPI, 1×1 windows, resize edges;
the theme's design tokens and the xterm palette), and round trips of the key and mouse
encodings (`input/tests.rs`, `docs/08` §6 item 4), the viewport cache (snapshots, damage with
scrolling, wide cells and clusters, history rows and the end of the history, reverse video).

The authoritative edge table is `docs/spec/docs/04-repository-structure.md` §2, enforced by
`cargo xtask check-deps` from `xtask/deps-rules.toml`.
