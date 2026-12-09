# Manual verification

Checks that need a capability CI and agents do not have (real macOS/Windows machines, a physical
display, signing accounts). Each release candidate records the result per OS. Items are added by
the work package that introduces the unverifiable behavior.

## Repository bootstrap (WP-00)

| ID | Check | Linux | macOS | Windows |
|---|---|---|---|---|
| MV-00-1 | Fresh clone: `cargo xtask setup` activates hooks and reports tools correctly | pending | pending | verified 2026-11-21 (author machine) |
| MV-00-2 | `git commit` without `-s` or with a non-conventional subject is rejected by the hook | pending | pending | verified 2026-11-21 (author machine) |
| MV-00-3 | `.githooks/*` keep the executable bit after clone | pending | pending | index mode 100755 verified |

## Windows PTY (spike S4, ADR 0026)

CI covers Windows Server 2025 (build 26100) and the author machine covers Windows 11 (build 26300). Older ConPTY builds were not exercised; the WP-05 contract suite must be run there.

| ID | Check | Linux | macOS | Windows |
|---|---|---|---|---|
| MV-S4-1 | Run `cd spikes/s4-windows-pty && cargo run --release -- all` (needs `pwsh` for the pwsh rows) on Windows 10 1809, 21H2 and 22H2: compare experiments 2 (exit codes), 5 (startup bytes) and 8 (`drop(master)` with an unread flooding child must return, not hang) with ADR 0026 | n/a | n/a | pending |
| MV-S4-2 | Same run on Windows 11 24H2 and 25H2 retail builds | n/a | n/a | pending (build 26300 verified 2026-11-21) |
| MV-S4-3 | Windows on ARM64 (aarch64): experiments 1, 2, 5 | n/a | n/a | pending |

## PTY backends (WP-05, ADR 0026)

CI runs the `PtyBackend` contract suite (`cargo nextest run -p ferrum-testkit --test pty_contract_native`) on `ubuntu-latest`, `macos-latest` and `windows-latest` (Windows Server 2025, build 26100). Builds CI does not have:

| ID | Check | Linux | macOS | Windows |
|---|---|---|---|---|
| MV-05-1 | Run `cargo nextest run -p ferrum-testkit --test pty_contract_native` on Windows 10 1809, 21H2 and 22H2; PT-12 (`close_does_not_hang_with_unread_output`) matters most: older conhost builds may block `ClosePseudoConsole` while output is unread | n/a | n/a | pending |
| MV-05-2 | Same suite on Windows 11 24H2/25H2 retail and on Windows on ARM64 | n/a | n/a | pending |
| MV-05-3 | Shell integration (FR-SESS-005) with fish 3.x and 4.x, PowerShell 7 (`pwsh`), Windows PowerShell 5.1 on desktop Windows 10/11 with the default execution policy (Restricted), and login shells (`bash -l`, `zsh -l`, `fish -l`): spawn through `ferrum_pty::shell_integration::inject`, check the user's startup files still load, OSC 7 and OSC 133 A/B/C/D appear, and zsh keeps its history in the user's `HISTFILE` (`echo $HISTFILE` is under the user's `ZDOTDIR` or `HOME`). CI covers bash on Linux/macOS, zsh on macOS (including `HISTFILE`), Windows PowerShell 5.1 with `PSExecutionPolicyPreference=Restricted` on Windows Server, non-login | pending | pending | pending |

## Render pipeline (spike S3, ADR 0025)

CI covered X11 under Xvfb, headless Wayland (weston) and a virtual macOS runner whose display clamped the window to 1024×642; the author machine covered Windows 11 at scale 1.0. Run from `spikes/s3-render-pipeline` with `bash run.sh <font.ttf> 3` (see the ADR for the font and the packages).

| ID | Check | Linux | macOS | Windows |
|---|---|---|---|---|
| MV-S3-1 | Memory and repaint at 1440×900 with a window the display does not clamp (physical machine, scale 1.0): compare with the ADR tables, in particular macOS idle `phys_footprint` (Q-20) | pending (desktop X11 and Wayland) | verified 2026-11-30 (maintainer Mac, Apple M2): 1440×900 at scale 1.0, base variant, `phys_footprint` 12.7 MiB after window creation, 24 MiB after 4 presents, 26–39 MiB after 5 s idle (Q-37); full repaint 200×60 at 1440×953, CPU median 0.53–0.64 ms typical and 1.32–1.45 ms dense | verified 2026-11-22 (author machine) |
| MV-S3-2 | The same on a display with scale factor 1.5 or 2.0, without `--physical`: record the surface-excluded and total figures of `AC-MEM-04` | pending | pending | pending |
| MV-S3-3 | Folder dialog resident cost (`--dialog`, a person selects a folder once and cancels once): xdg-portal under GNOME and KDE, `NSOpenPanel` on macOS; on Windows a selection instead of Cancel | pending | pending | Cancel verified 2026-11-22 (+5.0 to +5.1 MiB after closing) |
| MV-S3-4 | Full repaint of 200×60 dense text on a second Windows machine and on Apple silicon hardware, to compare with the SIMD blitter target (Q-19) | pending | pending | pending |

## Terminal state machine (WP-02, ADR 0028)

The author machine is an Apple M2; NFR-PERF-02, the reflow budget and the worker seal are judged on
the reference machine (maintainer decision Q-27; ASCII with the push is accepted as measured, Q-28).
Run on the i5-9400 (Windows 11), on a quiet machine, from the repository root at the tip of the WP-02 stack:

```
cargo xtask bench --quick
cargo xtask bench --save-baseline
git diff --stat benches/baselines/windows.json
```

The first run reports the `vt_*` and `scrollback_seal/*` benches as missing baselines (expected)
and fails if one is above its absolute ceiling (`xtask/src/bench/baseline.rs`: 2x the target).
The second writes the medians into `benches/baselines/windows.json`; commit that file in its own
PR with the printed numbers (MiB/s of `vt_parse/ascii_8mib` and `vt_parse/sgr_heavy_8mib` with the
push on, `vt_reflow/10k_lines_200_to_100_columns`, `scrollback_seal/fixture_chunks`, and the
"inline seals" lines the parse bench prints on stderr).

| ID | Check | Linux | macOS | Windows |
|---|---|---|---|---|
| MV-WP02-1 | NFR-PERF-02 with the scrollback push on (400 MB/s ASCII, accepted as measured per Q-28; 120 MB/s SGR-heavy), the reflow of 10 000 lines (40 ms) and the worker seal ceiling, measured with the commands above; baselines saved | not required | not required | pending maintainer run |

## Daemon IPC endpoint (WP-06, `docs/10` §2)

CI runs `crates/ferrum-platform/tests/ipc.rs` on all three OS (a same-user client connects; the
socket is 0600; a second Windows endpoint cannot take the pipe name). A peer of another user
cannot be created on a CI runner, so the refusal paths are checked by hand.

| ID | Check | Linux | macOS | Windows |
|---|---|---|---|---|
| MV-06-1 | Start `ferrumd` as user A; as user B (and as root on Unix), connect to A's endpoint: Unix `socat - UNIX-CONNECT:<run dir>/ferrumd.sock` (the run directory itself must refuse B: mode 0700), Windows `[System.IO.Pipes.NamedPipeClientStream]` on `ferrum-<hash>`; the connection is refused and the daemon logs `refused a connection` without the peer's details, and A's sessions are unaffected | pending | pending | pending |

## Renderer (WP-07)

CI runs the render tests on all three OS (golden images with the embedded font, compared bit for
bit; fallback and color emoji with the fixture fonts of `fixtures/fonts/`). NFR-PERF-03 is
measured on the maintainer's Mac and the hosted runners of the three OS (Q-35); the rest needs a
person and a display:

| ID | Check | Linux | macOS | Windows |
|---|---|---|---|---|
| MV-07-1 | NFR-PERF-03 (Q-19, Q-35): `cargo bench -p ferrum-render --bench repaint`, `render_repaint/dense_200x60` at most 2.5 ms, on the maintainer's Mac (Apple Silicon; the agent measures it on that machine) and on the GitHub-hosted runners | pass: 1.11 ms (hosted, EPYC 7763, run 45852750336) | pass: 0.89 ms (maintainer's Mac, Apple M2, agent run 2026-11-26); 1.02 ms (hosted, M1 virtual) | pass: 0.91 ms (hosted, EPYC 9V74) |
| MV-07-2 | HiDPI: with WP-08, a window at scale 1.25, 1.5 and 2.0 (per-monitor on Windows, Retina on macOS): text crisp, box-drawing lines continuous across cells, cursor and underline on whole pixels | pending | pending | pending |
| MV-07-3 | Color emoji by eye with the system fonts (Noto Color Emoji `CBDT`, Apple Color Emoji `sbix`, Segoe UI Emoji `COLR`): single emoji, ZWJ family, flag, keycap, skin tone, each in two cells | pending | pending | pending |
| MV-07-4 | A system family picked by name (DejaVu Sans Mono / Menlo / Consolas): regular, bold, italic and bold italic come from the family's own faces when installed | pending | pending | pending |

## UI and app (WP-08)

CI runs the UI logic headless (`ferrum-ui` tests: layout, titlebar, sidebar, keys, mouse, IME,
painting into a buffer) and the real `ferrum` driven by its test script (`FERRUM_TEST_SCRIPT`):
the latency harness, the reference scenario (`cargo xtask memcheck`) and the soak, on the three
OS (Linux under Xvfb). A person at
a display checks what only a window manager and a keyboard show. Start `ferrum` (it starts
`ferrumd`); on first launch it creates a project over the home directory with one session.

| ID | Check | Linux | macOS | Windows |
|---|---|---|---|---|
| MV-08-1 | A real shell runs (macOS: run through the test script on the maintainer's Mac, `docs/evidence/wp08/shell.png`): type commands, `Ctrl+C` interrupts, `Ctrl+D` exits (the session shows as exited in the sidebar), colors and Unicode render; close and reopen `ferrum`: the session is still there with its screen (`FR-SESS-001/002`) | pending | pending | pending |
| MV-08-2 | `vim` (macOS: started, edited and quit through the test script, `docs/evidence/wp08/vim.png`): insert, `Esc`, arrows, `:wq`; the alternate screen is restored; the wheel scrolls (alternate scroll) | pending | pending | pending |
| MV-08-3 | `htop` (macOS: started and quit through the test script, `docs/evidence/wp08/htop.png`): refreshes, F-keys and arrows work, mouse clicks select rows (SGR mouse), `q` quits; resize the window while it runs: it redraws at the new size | pending | pending | pending |
| MV-08-4 | Custom titlebar (`FR-UI-012`): drag moves the window, double-click maximizes and restores, minimize/maximize/close (Linux, Windows: close turns red on hover), right-click opens the window menu where the platform has one, 6 px edges and corners resize; macOS: traffic lights work over the transparent titlebar; `--native-titlebar` and *Titlebar style: Native* show the platform's titlebar instead | pending | pending | pending |
| MV-08-5 | IME (`FR-UI-016`): Japanese and Chinese input (ibus and fcitx5 on X11 and Wayland, macOS Kotoeri/Pinyin, Windows TSF): the composition shows underlined at the cursor, the candidate window sits at the cursor, committing types the text | pending | pending | pending |
| MV-08-6 | Keyboard layouts: macOS Option-as-Alt left/right/both/none (`terminal.option_as_alt`); Windows AltGr on German, Spanish and US-International layouts types `@ € \ { }` and is not a shortcut; Linux: shortcuts on a Cyrillic layout | pending | pending | pending |
| MV-08-9 | Kitty keyboard protocol: a kitty-protocol program (`kitten show_key -m kitty`) reports the expected codes, keypad keys included | pending | pending | pending |
| MV-08-7 | HiDPI (`FR-UI-013`, Q-36): at scale 1.25, 1.5 and 2.0 the chrome and the terminal text are crisp, 13 pt text is 13 logical px; moving the window to a monitor of another scale relayouts | pending | pending | pending |
| MV-08-8 | Status bar: project, branch (`.git/HEAD`), cwd (after changing directory, with shell integration), session count, and Ferrum's memory refreshing at most every 2 s with activity while visible, and not when minimized | pending | pending | pending |

## Later work packages

Rows for IME, compositor behavior, OS drag and drop, installers and signing are added with WP-11,
WP-16 and WP-18 (`docs/spec/docs/12-build-order.md`); HiDPI rows are in the renderer section.
