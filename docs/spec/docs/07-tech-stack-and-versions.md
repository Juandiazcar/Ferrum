# 07 — Tech Stack and Versions

Versions below were **verified on 2026-11-20** against crates.io (`max_stable_version`) and the Rust blog (`/releases/latest` → 1.100.0, dated 2026-11-12). They are the starting point for `[workspace.dependencies]`.

**Rule:** before adding or bumping any dependency, re-check crates.io (`curl -s -A "ferrum" https://crates.io/api/v1/crates/<name>`) and update this table with the date. Do not rely on memory or on this table once it is more than a month old. Dependabot/Renovate keeps `Cargo.lock` current automatically; this file records *decisions*.

## 1. Language and toolchain

| Item | Choice | Version | Notes |
|---|---|---|---|
| Rust | stable, pinned in `rust-toolchain.toml` | **1.100.0** (2026-11-12) | Update the pin monthly via a dedicated `chore(deps)` PR |
| Edition | 2024 | — | `resolver = "3"` (MSRV-aware) |
| MSRV (`rust-version`) | 1.97 | — | The sandbox used to write the spec had 1.97.0; do not use APIs newer than the MSRV unless the toolchain pin and MSRV are bumped together |
| Components | `rustfmt`, `clippy`, `llvm-tools-preview` | — | |
| Targets | `x86_64-unknown-linux-gnu`, `aarch64-unknown-linux-gnu`, `x86_64-apple-darwin`, `aarch64-apple-darwin`, `x86_64-pc-windows-msvc`, `aarch64-pc-windows-msvc` | — | Linux musl is out of scope |

## 2. Runtime dependencies (v1.0)

| Area | Crate | Version | Used by | Why / notes |
|---|---|---|---|---|
| Windowing | `winit` | 0.30.13 (re-verified 2026-12-09, latest stable; 0.31 not stable yet; `default-features = false`, `rwh_06`, `x11`, `wayland`, `wayland-dlopen`; MSRV 1.70; Apache-2.0) | app | Stable line at check time. No `wayland-csd-adwaita`: Ferrum draws its own titlebar (`docs/11` §4.1). Brings (`cargo tree -e normal`, distinct crates with itself): 60 on Linux (`calloop` 0.13.0, `smithay-client-toolkit` 0.19.2, `wayland-client` 0.31.15, `wayland-backend` 0.3.17, `wayland-protocols` 0.32.13 and `-plasma` 0.3.12, `x11rb` 0.13.2, `x11-dl` 2.21.0, `xkbcommon-dl` 0.4.2, `rustix` 0.38.44, `ahash`, `smol_str`, `cursor-icon`, `dpi`, `memmap2`, `percent-encoding`, `tracing`), 30 on macOS (`objc2` 0.5.3, `objc2-app-kit` 0.2.2, `objc2-foundation` 0.2.2, `block2` 0.5.1, `core-foundation` 0.9.4, `core-graphics` 0.23.2), 14 on Windows (`windows-sys` 0.52.0, `unicode-segmentation`). `unsafe`: FFI to the platform's windowing APIs throughout, as every windowing library; Ferrum calls only its safe API |
| Pixel presentation | `softbuffer` | 0.4.8 (re-verified 2026-12-09, latest stable; `default-features = false`, `x11`, `x11-dlopen`, `wayland`, `wayland-dlopen`: the X11 and Wayland client libraries are loaded at run time, as `winit` does, so building needs no system development packages; MSRV 1.71; MIT OR Apache-2.0) | platform (Linux, Windows) | CPU buffers, damage presentation; X11, Wayland, Win32, behind `ferrum-platform`'s `WindowPresenter`. Brings 37 crates on Linux (shared with `winit`: `wayland-*`, `x11rb`, `rustix` 1.1.6, `memmap2`; its own `tiny-xlib` 0.2.5, `as-raw-xcb-connection`, `fastrand`, `bytemuck`), 8 on Windows. `unsafe`: FFI to the platform's pixel APIs; Ferrum calls only its safe API. |
| Window handles | `raw-window-handle` | 0.6.2 (verified 2026-12-15, latest stable; `default-features = false`, `std`; MSRV 1.64; MIT OR Apache-2.0 OR Zlib) | app (through `winit`), platform | The window handle the window presenter takes (`WindowPresenter`, ADR 0029); the version `winit` and `softbuffer` pin |
| macOS presenter: Objective-C runtime | `objc2` | 0.6.5 (verified 2026-12-15, latest stable, already in `Cargo.lock` through `winit` and `softbuffer`; `default-features = false`, `std`; MSRV 1.71; MIT) | platform (macOS) | Messages to the window's `NSView` (`setWantsLayer:`, `layer`, `window`), its `NSWindow` (`screen`) and that `NSScreen` (`maximumFramesPerSecond`), and the main-thread check (ADR 0029). No new crate in the lockfile |
| macOS presenter: Core Foundation | `objc2-core-foundation` | 0.3.2 (verified 2026-12-15, latest stable, already in `Cargo.lock`; `default-features = false`, `std`, `CFCGTypes`, `CFDictionary`, `CFNumber`, `CFString`; MSRV 1.71; Zlib OR Apache-2.0 OR MIT) | platform (macOS) | The `IOSurface` creation properties and the layer geometry (ADR 0029) |
| macOS presenter: color space | `objc2-core-graphics` | 0.3.2 (verified 2026-12-15, latest stable, already in `Cargo.lock`; `default-features = false`, `std`, `CGColorSpace`; MSRV 1.71; Zlib OR Apache-2.0 OR MIT) | platform (macOS) | The device RGB color space the surfaces are tagged with (ADR 0029) |
| macOS presenter: surfaces | `objc2-io-surface` | 0.3.2 (verified 2026-12-15, latest stable, already in `Cargo.lock`; `default-features = false`, `std`, `objc2-core-foundation`, `IOSurfaceRef`, `IOSurfaceTypes`, `libc`; MSRV 1.71; Zlib OR Apache-2.0 OR MIT) | platform (macOS) | The `IOSurface`s the frames are painted into, up to 3: create, lock, unlock, in use, purgeable state (ADR 0029) |
| macOS presenter: layer | `objc2-quartz-core` | 0.3.2 (verified 2026-12-15, latest stable, already in `Cargo.lock`; `default-features = false`, `std`, `objc2-core-foundation`, `CALayer`, `CATransaction`; MSRV 1.71; Zlib OR Apache-2.0 OR MIT) | platform (macOS) | The `CALayer` that shows the surface and the transactions without implicit animations (ADR 0029) |
| 2D chrome drawing | `tiny-skia` | 0.12.0 (2026-11-25, latest stable; `default-features = false`, `std` + `simd`, no `png-format`) | render | rounded rects, gradients, shadows on cached tiles only. Brings `tiny-skia-path` 0.12.0, `arrayref` 0.3.9, `arrayvec` 0.7.8, `strict-num` 0.1.1 and `bytemuck` (no build scripts) |
| Fonts: shaping + raster | `swash` | 0.2.11 (2026-12-26, latest stable; `default-features = false`, `std` + `scale` + `render`) | render | one crate for shaping and rasterization incl. color glyphs; avoids `cosmic-text` weight. Brings `skrifa` 0.44.0, `read-fonts` 0.41.0, `font-types` 0.12.7, `bytemuck` 1.25.2 with `bytemuck_derive` 1.12.1, `zeno` 0.3.3, `yazi` 0.2.2 (no build scripts) |
| Font discovery | `fontdb` | 0.24.0 (2026-11-25, latest stable; `default-features = false`, `std` + `fs` + `memmap`, no fontconfig) | render | scans system fonts lazily; memory-maps files (through its own `memmap2`, only while a glyph is looked up or rasterized). Brings `slotmap` 1.1.1 (its `build.rs`, reviewed 2026-11-26, only reads the rustc version through `version_check`), `tinyvec` 1.13.3, `log` 0.4.35, `memmap2` 0.9.12; parses fonts with its own vendored parser |
| Font parsing | `ttf-parser` | 0.25.1 | — | not a dependency: `fontdb` 0.24 vendors its own copy of the parser |
| VT parsing | `vte` | 0.15.0 (2026-11-22, latest stable) | vt | state machine only; Ferrum owns the grid/handlers. `default-features = false`: the `no_std` buffer mode with a 1-byte OSC buffer, because `ferrum-vt` captures OSC strings itself with a 1 MiB cap (ADR 0028) |
| Unicode widths | `unicode-width` | 0.2.3 (2026-11-22, latest stable) | vt, ui | `default-features = false` (no `cjk` context widths); ui: the width of IME composition characters drawn over the cursor row (WP-08) |
| Grapheme clusters | `unicode-segmentation` | 1.14.0 (2026-12-26, latest stable) | vt, project | `default-features = false`; project: a project icon is one grapheme cluster (`FR-PROJ-001`) |
| Unicode normalization | `unicode-normalization` | 0.1.26 (verified 2026-11-24, latest stable) | config | NFC of `.ferrum` entry names, so names equal on APFS/NTFS are refused at export (`AC-DATA-01`); `default-features = false`; pulls `tinyvec`; MSRV 1.36; license (MIT OR Apache-2.0) AND Unicode-3.0 |
| PTY | `portable-pty` | 0.9.0 (2026-11-24, latest stable; `default-features = false`, no default features) | pty | Linux PTY only (ADR 0026; on macOS `rustix` opens the terminal, ADR 0034); last release Feb 2025 → wrapped behind `PtyBackend` so it can be replaced. Windows uses `windows-sys` directly |
| Windows APIs | `windows-sys` | 0.61.2 (2026-11-24, latest stable; `default-features = false`; `ferrum-pty` enables `Win32_Foundation`, `Win32_Security`, `Win32_Security_Authorization`, `Win32_Storage_FileSystem`, `Win32_System_Console`, `Win32_System_Pipes`, `Win32_System_SystemInformation`, `Win32_System_Threading`, and `Win32_System_Memory` for its tests only; `ferrum-platform` enables `Win32_Foundation`, `Win32_Security`, `Win32_Security_Authorization`, `Win32_Storage_FileSystem`, `Win32_System_IO`, `Win32_System_Memory`, `Win32_System_Pipes`, `Win32_System_SystemServices`, `Win32_System_Threading` for the named-pipe IPC endpoint, its DACL, the token checks of both ends, the owner-only run directory and `HeapCompact`, `docs/10` §2) | pty, platform | required by the direct ConPTY backend in `ferrum-pty` (`portable-pty` was insufficient on Windows: ADR 0026); prefer `-sys` (no bloat) |
| Unix syscalls | `rustix` | 1.1.6 (2026-11-24, latest stable; `default-features = false`; `ferrum-pty` uses `event`, `fs`, `process`, `stdio`, `termios` (and `event` + `process` for the exit watcher: `epoll`, `pidfd_open`, `kqueue`) and, on macOS, `pty` to open the terminal (ADR 0034); `ferrum-platform` uses `process` and `net` (`geteuid`, `SO_PEERCRED`) and `system` (`uname`: the host name `file://` links are checked against, `docs/10` §3 item 6); `net` added 2026-11-24, `system` 2026-12-16) | pty, platform, daemon | safe wrappers; avoids hand-written `libc` unsafe |
| libc (fallback) | `libc` | 0.2.191 (2026-11-24, latest stable; `default-features = false`) | platform, pty (macOS) | only for what `rustix` lacks (e.g., `mallopt`, `malloc_trim`; in `ferrum-platform` on Unix, `getpwuid_r` for the login shell and `malloc_trim(0)` on glibc; in `ferrum-pty`, the macOS process table `proc_listallpids`/`proc_pidinfo` to find the processes attached to a terminal, and `dup2` to end a grant that never returns (ADR 0034); in `ferrum-platform`, macOS `getpeereid` for the IPC peer check, `docs/10` §2) |
| Event loop I/O | `mio` | 1.2.6 (2026-12-26, latest stable) | daemon, pty (Windows), platform | no async runtime; `ferrum-platform`'s IPC endpoint is a `mio` source (Unix `UnixListener`, Windows `NamedPipe`) so the daemon loop polls clients with its PTYs (`docs/02` §5); on Windows `ferrum-pty`'s single I/O thread serves every ConPTY session's overlapped named pipe through it (`mio::windows::NamedPipe`, Q-31, see `docs/11`) |
| IPC sockets/pipes | `interprocess` | 2.4.11 (verified 2026-12-09, latest stable, released 2026-11-30; `default-features = false`: no `tokio`/`async`; MSRV 1.75; 0BSD OR Apache-2.0; brings `libc` on Unix, `recvmsg` 1.0.0 and `widestring` 1.2.1 on Windows, `doctest-file` 1.1.1 (a proc macro for its docs), `recvmsg` and `doctest-file` 0BSD, allowed in `deny.toml` as a BSD license, `docs/10` §6; 3 crates with itself on Unix, 6 on Windows; `unsafe`: socket and pipe FFI) | app | UDS + Windows named pipes with a uniform API, for the UI's blocking IPC thread; the daemon serves the endpoint with `mio` (maintainer decision Q-32) |
| Serialization | `serde` | 1.0.230 (re-verified 2026-12-09, latest stable) | all | derive only where needed; `default-features = false`, `std` + `derive` |
| Wire format | `postcard` | 1.2.0 (2026-11-24, latest stable; MSRV 1.88) | proto | compact, no-std friendly, deterministic; `default-features = false`, `use-std` (`to_io` into a reused buffer). Brings `cobs` (unused by the plain encoding) |
| Config format | `toml` | 1.2.3 (re-verified 2026-12-26, latest stable) | config, xtask | serde-based; atomic writes by us; `default-features = false` with `std`, `serde`, `parse`, `display` |
| Compression (scrollback) | `lz4_flex` | 0.14.2 | scrollback | pure Rust, `default-features = false`, `safe-encode`/`safe-decode` |
| mmap | `memmap2` | 0.9.12 | render (through `fontdb`) | fonts only. The scrollback spill file uses plain positional reads and writes from `std` (ADR 0027), because mapping needs `unsafe` |
| Byte search | `memchr` | 2.8.4 (2026-12-26, latest stable) | vt, scrollback | `default-features = false`, `std`; `vt` uses `memmem` for `ESC ]` and `memchr` for ESC |
| Regular expressions | `regex` | 1.13.2 (verified 2026-11-25, latest stable; MSRV 1.65; MIT OR Apache-2.0; with `regex-automata` 0.4.19 and `regex-syntax` 0.8.12, both latest) | daemon | the regex toggle of daemon search (FR-TERM-015, WP-06); `default-features = false`, `std` + `unicode-case` + `unicode-perl` (case-insensitive expressions fold Unicode as literal search does, `ferrum_scrollback::LiteralMatcher`) + `perf-dfa` (the lazy DFA: a case-insensitive Unicode expression over 10 000 lines takes 6.7 ms instead of 19 ms, `docs/03` §4 asks for 15 ms; no further crate); release `ferrumd` 2.36 MB stripped on macOS arm64 (NFR-SIZE-01: 3 MB) |
| Interruptible regular expressions | `regex-automata` | 0.4.19 (verified 2026-12-22, latest stable, released 2026-11-19; MSRV 1.65; MIT OR Apache-2.0; no `unsafe` in the part used) | daemon | the automaton of an expression, stepped byte by byte over a long line (FR-TERM-015): one call of `regex` cannot be interrupted and takes up to 0.6 s over 64 KiB, while a session's reflow or a cancel waits; `default-features = false`, `std` + `syntax` + `nfa-thompson` + `unicode-case` + `unicode-perl` + `unicode-word-boundary`. No new crate in the lockfile: `regex` is built on it |
| POD casts | `bytemuck` | 1.25.2 | vt; render only transitively (through `swash`'s `read-fonts`) | `Cell` ↔ bytes where needed |
| Small vectors | `smallvec` | 1.16.7 (2026-12-26, latest 1.x) | vt | only where profiling justifies |
| Fast hashing | `rustc-hash` | 2.1.5 (2026-12-26, latest stable) | vt, scrollback, render | interning tables (the scrollback style table too); `default-features = false`, `std` |
| Bit flags | `bitflags` | 2.13.2 (2026-11-22, latest stable) | vt | cell attrs, modes; `default-features = false` |
| Clipboard (macOS, Windows) | `arboard` | 3.7.0 (verified 2026-12-16, latest stable; `default-features = false`, `image-data`; MSRV 1.71; MIT OR Apache-2.0) | platform (macOS, Windows) | text + image (`FR-UI-011` reads images). Brings (`cargo tree -e normal -p arboard`, distinct crates with itself): 43 on macOS (`objc2-app-kit` 0.3, `objc2-core-graphics`; `image` 0.25.10 with `tiff`, which brings `tiff` 0.11.3, `zune-jpeg` 0.5.15, `fax` 0.2.7, `weezl` 0.1.12), 30 on Windows (`clipboard-win` 5.5.0, `error-code` 3.4.0; `image` with `png` and `bmp`); `image` also brings `moxcms` 0.8.2, `pxfm` 0.2.2, `byteorder-lite`, `quick-error`. Not used on Linux, where it serves the X11 selections on a thread of its own (`docs/14` Q-50). Linked into `ferrumd` through `ferrum-platform` but never loaded there: `ferrumd` links with `-dead_strip_dylibs` on macOS (`crates/ferrum-daemon/build.rs`), and the release `ferrumd` loads `libSystem` only. `unsafe`: FFI to each platform's clipboard API; Ferrum calls only its safe API |
| Clipboard (Linux, X11 and XWayland) | `x11rb` | 0.14.0 (verified 2026-12-22, latest stable; `default-features = false`, no features; MSRV 1.68; MIT OR Apache-2.0) | platform (Linux; a dev-dependency on macOS, for the fake-server test of `window_manager`) | The selections served by events on the UI's IPC thread (`docs/14` Q-50), through its connection written in Rust: `libxcb` is neither linked nor loaded. 6 crates with itself (`x11rb-protocol` 0.14.0, `gethostname`, `rustix`, `linux-raw-sys`, `bitflags`). Two are new in the lockfile, a second version of what is there: `winit` 0.30.13 and `softbuffer` 0.4.8 use `x11rb` 0.13.2. The duplicate goes when they move to 0.14. No `unsafe` without its features |
| Clipboard (Linux, Wayland) | `wayland-client` | 0.31.15 (verified 2026-12-22, latest stable, already in `Cargo.lock` through `winit`; `default-features = false`, `dlopen`; MSRV 1.71; MIT) | platform (Linux) | The connection of the data-control protocols (`docs/14` Q-50). `dlopen` as `winit` and `softbuffer` have it: `libwayland-client` is opened at run time, never linked, so `ferrum` starts without it. No new crate. `unsafe`: FFI to `libwayland`; Ferrum calls only its safe API |
| Clipboard (Linux, Wayland): protocols | `wayland-protocols`, `wayland-protocols-wlr` | 0.32.13, 0.3.12 (verified 2026-12-22, latest stable, already in `Cargo.lock` through `winit`; `default-features = false`, `client`, and `staging` for the first; MSRV 1.86 and 1.71; MIT) | platform (Linux) | `ext-data-control-v1`, else `wlr-data-control-unstable-v1`: the bindings generated from the protocols' XML. No new crate |
| X11 pointer at a drop | `x11-dl` | 2.21.0 (verified 2026-12-16, latest stable, already in `Cargo.lock` through `winit`; no features; MIT) | platform (Linux) | `XQueryPointer` on the window's Xlib connection when files are dropped (`docs/14` Q-46 option A: "an X11 crate already in the tree"); Xlib is opened at run time (`dlopen`), as `winit` does. No new crate in the lockfile. `unsafe`: one Xlib call with `// SAFETY:` (`pointer.rs`) |
| Image decode | `image` | 0.25.10 | render | `default-features = false`, features: `png`, `jpeg`, `gif`, `webp` only |
| PNG (direct) | `png` | 0.18.1 (2026-11-25, latest stable, re-verified 2026-12-22; `default-features = false`) | render (dev), platform, vt | kitty graphics PNG path (`image` is too heavy: decoders for formats no protocol needs), read row by row by `ferrum-vt`; a dev-dependency of `ferrum-render` today, encoding and decoding its golden images (`fixtures/render/`); `ferrum-platform` encodes pasted clipboard images with it (`FR-UI-011`, `clips.rs`). Brings `flate2` 1.1.11, `fdeflate` 0.3.7, `crc32fast` 1.5.6 (its `build.rs`, reviewed 2026-11-26, only runs `rustc --version` to enable stabilized CRC intrinsics), `simd-adler32` 0.3.10 and `miniz_oxide` 0.8.9 (a second version next to 0.9.1: `png` pins 0.8) |
| zlib | `flate2` | 1.1.11 (verified 2026-12-22, latest stable; `default-features = false`, `rust_backend`; MSRV 1.67; MIT OR Apache-2.0) | vt | the compressed images of the kitty graphics protocol (`o=z`, `FR-TERM-012`), inflated as a stream. Already linked through `png`; adds no crate |
| Base64 | `base64` | 0.23.1 (2026-11-22, latest stable) | vt | OSC 52, kitty graphics; `default-features = false`, `std` (no `simd-unsafe`) |
| Directories | `directories` | 6.0.0 (re-verified 2026-11-24, latest stable; `default-features = false`, it has no features) | platform | XDG / Library / AppData paths; brings `dirs-sys` 0.5 (the OS lookups), `option-ext` (MPL-2.0, unmodified, allowed by `docs/10` §6) and on Redox only `redox_users`/`libredox`; no `unsafe` of its own (`dirs-sys` calls the OS); no `rust-version` declared; MIT OR Apache-2.0; last release 2025-01-12 |
| Native menus (macOS) | `muda` | 0.22.3 (verified 2026-12-24, latest stable; `default-features = false`; MSRV 1.92; Apache-2.0 OR MIT) | app (macOS only) | standard app menu so Cmd+Q/H/M and Edit actions work. `unsafe`: AppKit through `objc2`; Ferrum calls only its safe API. Brings 4 crates new in the lockfile: itself, `keyboard-types` 0.8.3, `crossbeam-channel` 0.5.17 and `objc2-ui-kit` 0.3.2 (iOS only, not built) |
| File dialogs | `rfd` | 0.18.0 (verified 2026-12-10, latest stable, released 2026-11-07; `default-features = false`, `xdg-portal` only: the portal over D-Bus through its own client and `pollster`, no `gtk3`, no `wayland` (the helper passes no parent window); MSRV 1.92; MIT; brings 6 crates with itself on Linux (`libc`, `log`, `percent-encoding`, `pollster` 1.0.3, `raw-window-handle`), 13 on macOS (`objc2` 0.6.5, `objc2-app-kit` 0.3.2, `objc2-foundation` 0.3.2, `objc2-core-foundation` 0.3.2, `objc2-uniform-type-identifiers` 0.3.2, `block2` 0.6.2, `dispatch2` 0.3.1), 5 on Windows (`windows-sys` 0.61.2); `unsafe`: FFI to the platform dialogs; Ferrum calls only its safe API) | app | folder picker for projects, export/import; evaluate memory/size (S3); fallback = in-app path input + drag & drop. Runs only in the `ferrum --pick-folder` helper process (ADR 0025, Q-06) |
| Color parsing | `csscolorparser` | 0.9.2 | config | theme import (`#rrggbb`, `rgb()`, names). **Not a dependency** (WP-13): the imported formats write hexadecimal colors only, which `Rgb::parse` reads |
| Plist (iTerm themes) | `plist` | 1.11.0 (checked 2026-12-23) | config | only for `.itermcolors` import; write a minimal parser if the crate proves heavy (measure at WP-13). **Not a dependency**: measured at WP-13 on macOS arm64 (release, `opt-level = "s"`, LTO, stripped, `default-features = false`): +99 472 bytes and 12 crates (`quick-xml`, `time`, `base64`, `indexmap`, …), so `ferrum-config` reads the presets with its own bounded parser |
| Archives (export) | `tar` | 0.4.47 (re-verified 2026-12-26, latest stable) | config | `.ferrum` = tar + zstd; `default-features = false` (no `xattr`): entries carry fixed metadata only |
| Zstd | `zstd` | 0.14.5 (re-verified 2026-12-26, latest stable at least 7 days old; bundles zstd 1.6.0 through `zstd-sys` 2.2.0, built by its `build.rs` with `cc`, no network) | config | export archives only; `default-features = false` (no `legacy`, `arrays`, `zdict_builder`) + `thin` (added 2026-12-23: the C library built for size, same format; `ferrum` 209 KB smaller on Linux x86_64, NFR-SIZE-01; it compresses at 240 instead of 300 MB/s and decompresses at 723 instead of 1 238 MB/s, 9.2 MB of sources at level 3 on an Apple M2); 4 MiB window enforced on the decoder |
| CLI args | `lexopt` | 0.3.2 | app, daemon | tiny; `clap` is only used in `xtask` |
| xtask CLI | `clap` | 4.6.10 (verified 2026-12-26) | xtask only | derive parser for `cargo xtask`; never in shipped binaries |
| xtask graph check | `cargo_metadata` | 0.23.1 (verified 2026-11-21) | xtask only | typed `cargo metadata` for `check-deps`; brings `serde_json`, build tooling only |
| xtask bench baselines | `serde_json` | 1.0.157 (verified 2026-12-09, latest stable) | xtask only | reads criterion `estimates.json` and reads/writes `benches/baselines/*.json`; already compiled as a dependency of `cargo_metadata`, never in shipped binaries |
| Unique ids | `uuid` | 1.29.3 (verified 2026-11-24, latest stable; MSRV 1.89) | project, proto | One row for both uses: project ids (`ProjectId`, a random UUID so imported projects never collide, maintainer decision Q-29, `docs/04` §4; WP-04) and protocol ids (WP-03). The workspace entry is `default-features = false` without features; each crate enables what it uses (`ferrum-project`: `v4` + `serde`, which pulls `getrandom` 0.4 for OS randomness). Phase 2 uses the same crate |
| OS randomness | `getrandom` | 0.4.4 (verified 2026-12-26, latest stable; `default-features = false`; already compiled through `uuid`) | platform | the 32-byte handshake nonce of the daemon (`docs/10` §2); a direct dependency instead of drawing bytes from UUIDs |
| mimalloc control | `libmimalloc-sys` | 0.1.49 (verified 2026-11-25, latest stable; already compiled under `mimalloc`; MIT) | platform (macOS) | `default-features = false`, `extended`: `mi_collect(true)` returns freed memory of the macOS allocator when the daemon is idle (`docs/03` §3 rule 7, ADR 0016) |
| Error types | `thiserror` | 2.0.21 (2026-11-23, latest stable) | libs | `default-features = false`, `std` |
| Error context (bins) | `anyhow` | 1.0.105 (bumped 2026-11-24, latest stable; `default-features = false`, `std`) | app, daemon, xtask | `ferrumd` (`src/main.rs`) only in the daemon crate |
| Logging | `tracing` | 0.1.45 (2026-12-26, latest stable) | all | `default-features = false`, `std` and `release_max_level_warn` (the `max_level_*` features compile out debug/trace in release) |
| Log sink | `tracing-subscriber` | 0.3.24 (re-verified 2026-12-26, latest stable) | app, daemon | `default-features = false`, `fmt` + `std`; own tiny rotating file writer (`ferrum_daemon::logging`, 1 MB x 3) |
| Update download | `ureq` | 3.6.0 (2026-12-24, latest stable; `default-features = false`, `rustls-no-provider`, `platform-verifier`) | app (updater) | blocking, small; `rustls` backend; only in `ferrum-update` (ADR 0030) |
| TLS | `rustls` | 0.23.49 (2026-12-24, latest stable; `default-features = false`, `ring`, `std`) | app (updater) | no OpenSSL; `ring` is 0.5 MB smaller than aws-lc-rs |
| Signature verify | `minisign-verify` | 0.3.2 (2026-12-24, latest stable; `default-features = false`) | app (updater) | verify update manifests/artifacts; `minisign` 0.11.0 signs those of its tests |
| Hash | `sha2` | 0.11.3 (2026-12-24, latest stable; `default-features = false`) | updater, xtask | |
| Allocator (ADR 0016) | system allocator on Linux and Windows; `mimalloc` 0.1.52 on macOS only (target dependency of app and daemon); re-verified 2026-11-24, `default-features = false` as in spike S2; `tikv-jemallocator` 0.7.0 evaluated, not chosen (not applicable on Windows MSVC) | — | app, daemon | decided by spike S2 per OS |

### Spike-only dependencies (never in product crates)

Used only by throwaway packages under `spikes/` (own workspace and lockfile, excluded from the product workspace, CI lints and `deny.toml`). Versions already listed in this document (`vte`, `lz4_flex`, `unicode-width`, `anyhow`, `dhat`) are used at the same version.

| Crate | Version (verified) | Spike | Reason |
|---|---|---|---|
| `alacritty_terminal` | 0.26.0 (2026-11-21) | S1 | Measure its per-session scrollback memory against Ferrum's encoder (ADR 0024). Rejected for the product (§3) |
| `dhat` | 0.3.3 (2026-11-21, latest stable) | S1 | Safe heap accounting (`HeapStats`) instead of a hand-written allocator; no `unsafe` in the spike (§4 lists it for tests) |
| `portable-pty` | 0.9.0 (2026-11-21, latest stable; released 2025-02-11) | S4 | Measure ConPTY and Unix PTY behavior and decide keep vs direct `windows-sys` (ADR 0026). Same version as the product table above |
| `mimalloc` | 0.1.52 (2026-11-21, latest stable; released 2026-05-22; bundles mimalloc 2.3.2 through `libmimalloc-sys` 0.1.49) | S2 | Allocator candidate measured against the system allocator and jemalloc on the S1 workload (ADR 0016). Also in the product table above (macOS only) |
| `tikv-jemallocator` | 0.7.0 (2026-11-21, latest stable; released 2026-05-25) | S2 | Allocator candidate (ADR 0016); not applicable on Windows MSVC, so the spike resolves it on non-MSVC targets only. Not chosen for the product |
| `anyhow` | 1.0.104 (2026-11-21, latest stable) | S4 | Error context in the harness binary (`docs/05` §3: bins may use `anyhow`); same version as the product table |

### Phase 2 only (not in v1.0 builds)

| Area | Crate | Version | Notes |
|---|---|---|---|
| Secret storage (master key) | `keyring` | 4.2.0 | OS keychain / Credential Manager / Secret Service |
| AEAD | `chacha20poly1305` | 0.11.0 | vault file encryption |
| KDF | `argon2` | 0.6.0 | passphrase for export |
| Zeroing | `zeroize` | 1.9.2 | secrets in memory |
| Time | `jiff` | 1.0.1 | usage windows/resets |
| JSON | `serde_json` | 1.0.157 | provider APIs, MCP |
| Async runtime | `tokio` 1.54.1 **or** blocking threads + `ureq` | — | decided in an ADR at P2-01; **banned in v1.0** (`deny.toml`) |

## 3. Evaluated and rejected

| Candidate | Reason |
|---|---|
| `alacritty_terminal` 0.26.0 | Scrollback stored as full cells → ~10× over the memory budget; no scroll-off hook (`docs/02` §3.3). Its ref-tests are used as fixtures instead |
| `wgpu` / any GPU path | Violates "CPU for max compatibility" and costs 30–100 MB of driver memory |
| `egui`, `iced`, `slint`, `gpui` | Each brings its own renderer/text stack and RAM floor; the UI surface is small enough to build directly |
| Tauri / Electron / webview | Memory floor far above 50 MB |
| `tokio` (v1.0) | Not needed; adds size and resident memory; Windows PTY needs threads anyway |
| `gix` 0.90.0 | Heavy; only the branch name is needed → read `.git/HEAD` directly |
| `cosmic-text` | Heavier than `swash` + our cell grid layout |
| `rustybuzz` 0.20.1 | Last release 2024-11; `swash` shapes adequately for ligatures |
| `notify` 8.2.2 | No file watching needed: settings change through the UI |
| `sysinfo` | Large; own-process memory is a 30-line platform function per OS |
| `reqwest` | Heavy; `ureq` suffices for the updater |
| `rusqlite` 0.43.0 | TOML files are enough for config/projects; revisit only if usage history in Phase 2 needs queries |
| `clap` in shipped binaries | ~hundreds of KB; `lexopt` is enough |
| `crossbeam-channel` 0.5.17 / `parking_lot` 0.13.0 | `std::sync::mpsc` (bounded `sync_channel`) and `std` locks are sufficient; add only with a benchmark proving need |

## 4. Development and CI tooling

| Tool | Version (2026-11-20) | Purpose |
|---|---|---|
| `cargo-nextest` | 0.9.152 | fast test runner |
| `cargo-deny` | 0.22.0 | licenses, bans, advisories, sources |
| `cargo-audit` | 0.23.0 | RustSec scan (nightly job) |
| `cargo-llvm-cov` | 0.9.2 | coverage (report only; no coverage gate) |
| `cargo-hack` | 0.6.46 | feature-matrix checks |
| `cargo-machete` | 0.10.1 | unused dependencies |
| `cargo-fuzz` | 0.13.2 | libFuzzer targets (needs nightly toolchain in that job only) |
| `libfuzzer-sys` | 0.4.13 (2026-11-22, latest stable) | fuzz targets only: the `fuzz/` package of a crate (own workspace, nightly in the fuzz job only), `default-features = false` + `link_libfuzzer`; never in product crates |
| `cargo-bloat` | 0.12.1 | binary size attribution (last release 2024-05; still works) |
| `criterion` | 0.8.2 | benchmarks |
| `proptest` | 1.12.0 (2026-11-23, latest stable) | property tests (`ferrum-scrollback`, `ferrum-vt`; `default-features = false`, `std`) |
| `insta` | 1.49.0 (2026-11-23, latest stable) | snapshot/golden tests (`default-features = false`; `ferrum-vt` fixtures, `ferrum-render` golden images as binary snapshots) |
| `dhat` | 0.3.3 (2026-11-23, latest stable) | allocation counting in tests (`default-features = false`) |
| `terminal_size` | 0.4.4 (2026-11-24, latest stable; released 2026-03-23) | `ferrum-testkit` only: the `ferrum-pty-helper` child of the `PtyBackend` contract suite reports the terminal size it sees (PT-15) without `unsafe`; depends only on `rustix` (Unix) and `windows-sys` 0.61 (Windows), both already in this table (`default-features = false`) |
| `git-cliff` | 2.14.2 | changelog |
| `typos-cli` | 1.52.2 | typo check |
| `taplo-cli` | 0.10.0 | TOML formatting |
| `cargo-vet` | 0.10.3 | optional supply-chain audits |
| `cargo-dist` | 0.34.0 | evaluate for release automation (name/state may have changed; fallback is a hand-written matrix workflow) |
| `cargo-packager` | 0.11.8 | alternative packager to evaluate for .deb/.msi/.dmg |
| `vttest` | system package | manual VT conformance runs |
| GitHub Actions | resolved at WP-00 (2026-11-21), `install-action` and `rust-toolchain` on 2026-12-26, pinned by SHA in `.github/workflows/ci.yml` | `actions/checkout` v7.0.1, `Swatinem/rust-cache` v2.9.3, `taiki-e/install-action` v2.91.8, `dtolnay/rust-toolchain` (default-branch SHA, no releases); `actions/upload-artifact` v7.0.2 is resolved but unused until a job needs it; Dependabot keeps them current |

## 5. Fonts and assets

- Embedded font (decided): **JetBrains Mono as a variable font** (SIL OFL 1.1), subset to Latin + Latin-ext + box drawing + block elements + powerline (≤ 350 KB), used for both terminal and UI chrome with weight steps 400–800 (`docs/09` §9). Check the latest release at WP-07, subset it, ship the license text. System fonts are preferred when the user selects one.
- Symbols fallback: a small Nerd-Font-symbols subset is **not** bundled by default (size); offered as an optional download in settings in v1.x.
- Emoji: system emoji font (Noto Color Emoji / Apple Color Emoji / Segoe UI Emoji) via `fontdb`.

## 6. Toolchain bootstrap in restricted environments

If `rustup` cannot download the pinned toolchain (network allow-list), use the installed toolchain ≥ MSRV and record the situation in `PROGRESS.md`; CI (which has full network) is the source of truth for the pinned build. Do not edit `rust-toolchain.toml` to match a sandbox.
