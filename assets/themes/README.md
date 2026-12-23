# assets/themes

Built-in themes as TOML files (dark themes only in v1.0, decision Q-07), compiled into `ferrum-ui`
(`theme.rs`), in the order of docs/09 §9:

- `ferrum-dark.toml`: **Ferrum Dark**, the default theme.
- `ferrum-midnight.toml`: **Ferrum Midnight**, cooler and deeper.
- `solarized-dark.toml`, `gruvbox-dark.toml`, `nord.toml`, `dracula.toml`, `catppuccin-mocha.toml`,
  `tokyo-night.toml`, `one-dark.toml`: palettes of other authors; licenses and sources in
  `THIRD_PARTY.md`. Their terminal colors are as published; the `[ui]` colors are Ferrum's and are
  at least 4.5:1 as text (docs/09 §9), which `ferrum-ui`'s tests check for every theme.
