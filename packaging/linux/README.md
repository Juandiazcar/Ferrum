# packaging/linux

What `cargo xtask dist` packs on Linux (ADR 0030): the desktop file, the AppStream metainfo and `AppRun`, the
start of the AppImage. The metadata of the `.deb` and `.rpm` is in `crates/ferrum-app/Cargo.toml`.

It needs `cargo-deb`, `cargo-generate-rpm`, `tic` and `mksquashfs`, and in `FERRUM_APPIMAGE_RUNTIME` the path of
`runtime-ARCH` from `AppImage/type2-runtime`; `.github/actions/packaging-tools` has the versions and its hash.
