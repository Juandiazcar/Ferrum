# packaging/windows

`ferrum.wxs` and `license.rtf`: the installer, which `cargo xtask dist` builds with WiX 5.0.2 and its UI extension
(ADR 0030). `scoop/` and `winget/`: templates that `cargo xtask dist manifest` fills in.

- `ferrum.manifest` (WP-16): Per-Monitor-v2 DPI awareness, long paths and the supported system. The build
  scripts of `ferrum-app` and `ferrum-daemon` embed it with the MSVC linker, so the installer adds nothing.
