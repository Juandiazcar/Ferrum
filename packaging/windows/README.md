# packaging/windows

WiX sources, application manifest, winget and scoop manifests.

- `ferrum.manifest` (WP-16): Per-Monitor-v2 DPI awareness, long paths and the supported system. The build scripts
  of `ferrum-app` and `ferrum-daemon` embed it with the MSVC linker, so an installer adds nothing.

**Filled by:** WP-16 (manifest) and WP-18.
