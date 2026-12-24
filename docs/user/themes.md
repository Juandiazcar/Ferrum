# Themes and fonts

Choose the theme and the font in Settings → Appearance. All themes are dark.

## Built-in themes

- Ferrum Dark
- Ferrum Midnight
- Solarized Dark
- Gruvbox Dark
- Nord
- Dracula
- Catppuccin Mocha
- Tokyo Night
- One Dark

![Settings, Appearance](../images/settings.png)

## Import a theme

*Import theme* (Settings → Import / Export) reads a color file of Alacritty (TOML or YAML), iTerm2
(`.itermcolors`), Windows Terminal (a scheme or its `settings.json`), Kitty (`.conf`) or base16. The file
may have at most 256 KiB. A light theme is refused.

## Write a theme

Save a file such as `my-theme.toml` in the `themes` folder of the
[configuration folder](install.md#where-ferrum-keeps-its-files):

```toml
schema_version = 1

[meta]
name = "My Theme"
author = "Me"
variant = "dark"

[colors]
foreground = "#d7dae0"
background = "#101214"
cursor = "#e8590c"
cursor_text = "#101214"
selection_bg = "#3a2a20"
selection_fg = "#d7dae0"
ansi = [
  "#1f2227", "#f0524d", "#4cc38a", "#e5b567", "#5c9cf5", "#c678dd", "#56c2d6", "#c4c9d1",
  "#8b939e", "#ff7a6e", "#6ee0a6", "#f2cd87", "#84b8ff", "#dc9cf0", "#7fdcec", "#f3f5f8",
]

[ui]
sidebar_bg = "#0b0d0f"
sidebar_fg = "#d7dae0"
accent = "#e8590c"
border = "#23272d"
status_bg = "#0b0d0f"
status_fg = "#9aa1ac"
danger = "#f0524d"
warning = "#e5b567"
success = "#4cc38a"
muted = "#9aa1ac"
tertiary = "#7c8591"

[fonts]
family = "Fira Code"
size = 14
```

`[fonts]`, `muted`, `tertiary` and `bright_foreground` can be left out. The font of a theme is used only
while the font setting is the default. Ferrum reads at most 256 themes of yours.

## Readability

- **Minimum contrast** moves text toward white or black until it can be read. 1, the default, leaves the
  colors of programs alone; 4.5 suits most text.
- **Ligatures** are off until you turn them on for the font in use. Each font keeps its own choice, and
  the character under the cursor shows as it is.
- **Font size** changes with `Ctrl+=` and `Ctrl+-` / `Cmd+=` and `Cmd+-`, and goes back with `Ctrl+0` /
  `Cmd+0`.
- **UI scale** changes the size of the window's own text and buttons, not the terminal's.
