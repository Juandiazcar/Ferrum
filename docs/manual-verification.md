# Manual verification

Checks that need a capability CI and agents do not have (real macOS/Windows machines, a physical
display, signing accounts). Each release candidate records the result per OS. Items are added by
the work package that introduces the unverifiable behavior.

## Run R1: macOS, by script (2026-12-26)

`run R1` in the tables is this: commit `a8d9caec`, release build, macOS 27.0.1, Apple M2, scale 2.0. An agent drove the real `ferrum` and
`ferrumd` with `FERRUM_TEST_SCRIPT` in folders of their own and read the pictures of the window's own buffer. No person looked at the
screen, and no mouse or real key was used: `passed` covers what a script can tell, `partial` says what is still pending.

What failed, with the way to see it (nothing is fixed here):

| | Finding | How to see it |
|---|---|---|
| R1-1 | Pasted images stay on disk when a signal ends the daemon (`docs/10` says they are wiped on its exit) | Paste an image, `kill` the `ferrumd`, list `clips` in its runtime folder: also there after the next start, until they are 24 hours old |
| R1-2 | The focus ring is lost after Enter in the field of *Import theme* | Settings, *Import / Export*, type the path of a theme, Enter: no ring until the next `Tab` |
| R1-3 | `Tab` skips controls that are out of view in the review of an import | Window of 1000×640, import an archive with a missing folder, `Tab` from *Replace*: it goes to *Cancel*, not to the folder's field; after `Page Down` it is reached |
| R1-4 | `docs/user/compat.md` says it lists every sequence that is not implemented, but not DECREQTPARM (`CSI x`) and the window reports `CSI 11`, `13` and `15 t`, which had no answer | `vttest`, menus 6 and 11; or `printf '\e[x'; cat -v` |
| R1-5 | *New project* shows 11 of its 12 colors: the last one is outside the dialog, but `Tab` stops on it and Enter chooses it | *New project*, `Tab` past the last color, Enter: the field says `#7fdcec`. *Change color/icon* shows the 12 |
| R1-6 | A session cannot be moved to a project with fewer folders, and nothing says so | *Front + back* in a project with two folders, focus *back* in the sidebar, `Cmd+Opt+Shift+Left` to a project with one: it stays, the ring goes, and `ferrumd.log` has "a project change was refused error=root index 1 does not exist" |
| R1-7 | After the focused session is moved to another project, no pane has the focus | The same with *front*: *back* alone is shown with a hollow cursor, what is typed does not show there, and `Cmd+D` does nothing |
| R1-8 | *not a folder* is cut away when the path is long, so *Create* is off without a reason | *New project*, add a folder that does not exist with a path of some 40 characters; with `/no/x` the note shows |
| R1-9 | Some frames of scrolling take over 4 ms | `cargo xtask scroll`; known, `PROGRESS.md` |

## Run R2: what failed in R1, on the corrected code (2026-12-26)

`run R2` in the tables: commit `deecc36c` (tag `deps-dec-r3`), the same Mac, way and limits as run R1. Only the findings, their rows and what
the fixes changed nearby were repeated, so the other results, and every size and time, are of R1 and its commit.

| | Seen in R2 |
|---|---|
| R1-1 | Fixed. SIGTERM, SIGINT and SIGHUP leave no clip, no socket and no nonce; what `kill -9` leaves goes at the next start. A folder of the user's keeps its clips up to 24 hours (provisional rule) |
| R1-2 | Fixed: the field keeps the keyboard and shows it, and `Tab` goes on to *Browse...* |
| R1-3 | Fixed: from *Replace*, `Tab` goes to the folder's field, which comes into view |
| R1-4 | Fixed: all of them are in the list. `CSI x`, `11 t`, `13 t` and `15 t` were asked again: no answer, as it says |
| R1-5 | Fixed: 12 colors with a ring on each of the last two, also at 480 wide and at 300, where they are thin |
| R1-6 | Fixed: *back* moves to the project with one folder and back again, and starts in its own folder after a restart |
| R1-7 | Fixed: the pane that stays has the focus, takes what is typed, and `Cmd+D` splits it |
| R1-8 | Fixed: *not a folder* and the branch show beside a long path, which is cut instead, also in *Add directory* |
| R1-9 | Not measured again: known, `PROGRESS.md` |

In a window 300 wide the presets of a recipe are all there, with *One terminal* and *Front + back* cut, as is *not a folder*.

New:

| | Finding | How to see it |
|---|---|---|
| R2-1 | A session that runs is called by the new default profile when that changes, although its program is the old one. `a8d9caec` does it too | With a profile *mine* that runs `/bin/bash`, open a session of `zsh` (*zsh · home*), choose *mine* in Settings, *Shells & profiles*, *Default profile*: the sidebar says *mine · home*, and `echo $0` says `/bin/zsh`. An import that brings a default profile does the same |

## Run R3: R2-1 and the fuzzing, on the code of v1.0 (2026-12-26)

`run R3` in the tables: commit `44156ed1` (`main` after #200), the same Mac, way and limits as run R1.

| | Seen in R3 |
|---|---|
| R2-1 | Fixed. With *zsh · home* running, another default profile chosen in the settings, and one brought by an import (*Merge*), leave its name; a window opened later shows it too. A new session has the name of the new default |
| Quoting | By the program that runs, not by the default profile. The test script cannot drop a file, so an image was pasted: its path goes through the same function. Its folder was named `a'b \'(touch PWNED1) $(touch PWNED2);touch PWNED3 c`. In `zsh` with a default of `fish`, in `fish` with a default of `bash`, and in `env fish`, `cat <` that path gave the whole image and no `PWNED` file appeared. A profile renamed or removed meanwhile was not tried here: the tests have it |

Fuzzing (MV-GATE-3): an hour of each of the six targets on this commit, two at a time, with the inputs of the first attempt as the seed. No
crash, no input over 10 s and no memory over 2 048 MB:

| Target | Inputs run | Coverage | Corpus | Peak memory |
|---|---|---|---|---|
| `parse` | 1 296 198 | 10 568 | 9 050 | 1 071 MB |
| `payload` | 3 061 761 | 10 349 | 8 861 | 1 044 MB |
| `decode` | 132 961 077 | 5 487 | 7 876 | 780 MB |
| `decode_chunk` | 665 354 354 | 370 | 217 | 604 MB |
| `load` | 54 862 049 | 5 521 | 4 982 | 1 141 MB |
| `theme` | 60 051 155 | 5 750 | 6 435 | 1 031 MB |

`load` and `theme` ran in two parts, with a pause between them. The first attempt, on `a8d9caec`,
was stopped when the code changed. It had no crash, hang or memory over the limit: an hour of `parse`, of `payload` and of `decode` (287
million inputs), 59 minutes of `decode_chunk` (603 million), nothing of `load` and `theme`.

MV-GATE-3 on Linux and Windows, 2026-12-27, on `4e11ce79`: an hour of each target on GitHub's hosted runners (`ubuntu-latest` and `windows-latest`, run 52115888588), with the
corpus of the repository as the seed. No crash, no input over 10 s and no memory over 2 048 MB. These machines are slower than the Mac above, so
they ran fewer inputs:

| Target | Inputs, Linux | Coverage | Peak memory | Inputs, Windows | Coverage | Peak memory |
|---|---|---|---|---|---|---|
| `parse` | 651 724 | 10 131 | 742 MB | 194 969 | 9 296 | 664 MB |
| `payload` | 1 231 787 | 9 267 | 619 MB | 639 412 | 9 014 | 688 MB |
| `decode` | 137 688 817 | 5 451 | 608 MB | 56 312 308 | 5 442 | 729 MB |
| `decode_chunk` | 163 423 590 | 377 | 545 MB | 22 644 313 | 379 | 617 MB |
| `load` | 32 663 451 | 5 568 | 821 MB | 14 832 797 | 5 472 | 565 MB |
| `theme` | 29 858 139 | 5 623 | 686 MB | 6 766 544 | 5 301 | 596 MB |

## Repository bootstrap (WP-00)

| ID | Check | Linux | macOS | Windows |
|---|---|---|---|---|
| MV-00-1 | Fresh clone: `cargo xtask setup` activates hooks and reports tools correctly | pending | passed, run R1: `core.hooksPath` is `.githooks`, the toolchain and the five tools are found, exit code 0 | verified 2026-11-21 (author machine) |
| MV-00-2 | `git commit` without `-s` or with a non-conventional subject is rejected by the hook | pending | passed, run R1: both refused, a good message accepted | verified 2026-11-21 (author machine) |
| MV-00-3 | `.githooks/*` keep the executable bit after clone | pending | passed, run R1: `commit-msg` and `pre-push` are `-rwxr-xr-x` in a fresh clone | index mode 100755 verified |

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
| MV-05-3 | Shell integration (FR-SESS-005) with fish 3.x and 4.x, PowerShell 7 (`pwsh`), Windows PowerShell 5.1 on desktop Windows 10/11 with the default execution policy (Restricted), and login shells (`bash -l`, `zsh -l`, `fish -l`): spawn through `ferrum_pty::shell_integration::inject`, check the user's startup files still load, OSC 7 and OSC 133 A/B/C/D appear, and zsh keeps its history in the user's `HISTFILE` (`echo $HISTFILE` is under the user's `ZDOTDIR` or `HOME`). CI covers bash on Linux/macOS, zsh on macOS (including `HISTFILE`), Windows PowerShell 5.1 with `PSExecutionPolicyPreference=Restricted` on Windows Server, non-login | pending | partial, run R1: `zsh -l`, `fish -l` 4.10 and `bash -l` 3.2 load their startup files and leave them unchanged, prompt jumps (OSC 133) and the folder (OSC 7) work, `HISTFILE` is under `HOME`. `pwsh` and fish 3.x pending: not installed | pending |

## Render pipeline (spike S3, ADR 0025)

CI covered X11 under Xvfb, headless Wayland (weston) and a virtual macOS runner whose display clamped the window to 1024×642; the author machine covered Windows 11 at scale 1.0. Run from `spikes/s3-render-pipeline` with `bash run.sh <font.ttf> 3` (see the ADR for the font and the packages).

| ID | Check | Linux | macOS | Windows |
|---|---|---|---|---|
| MV-S3-1 | Memory and repaint at 1440×900 with a window the display does not clamp (physical machine, scale 1.0): compare with the ADR tables, in particular macOS idle `phys_footprint` (Q-20) | pending (desktop X11 and Wayland) | verified 2026-11-30 (maintainer Mac, Apple M2): 1440×900 at scale 1.0, base variant, `phys_footprint` 12.7 MiB after window creation, 24 MiB after 4 presents, 26–39 MiB after 5 s idle (Q-37); full repaint 200×60 at 1440×953, CPU median 0.53–0.64 ms typical and 1.32–1.45 ms dense | verified 2026-11-22 (author machine) |
| MV-S3-2 | The same on a display with scale factor 1.5 or 2.0, without `--physical`: record the surface-excluded and total figures of `AC-MEM-04` | pending | passed, run R1: scale 2.0. Ferrum itself, reference scenario: 48.42 MB in total, 27.68 MB without the surface (MV-GATE-1). The spike, 1440×900 points, `phys_footprint` in three runs: 12.9 MB after the window, 56.0 MB after 4 presents, 102.5 to 102.6 MB after 5 s idle, with 20.7 MB for each of its buffers | pending |
| MV-S3-3 | Folder dialog resident cost (`--dialog`, a person selects a folder once and cancels once): xdg-portal under GNOME and KDE, `NSOpenPanel` on macOS; on Windows a selection instead of Cancel. WP-09 runs the dialog in the `ferrum --pick-folder` helper (MV-09-4), so the UI process keeps none of it | pending: needs a desktop session with the portal | helper with `NSOpenPanel` open measured 2026-12-10 (MV-09-4): peak RSS 48.0 MiB, `phys_footprint` 15 MB; select and cancel by a person pending | Cancel verified 2026-11-22 (+5.0 to +5.1 MiB after closing) |
| MV-S3-4 | Full repaint of 200×60 dense text on a second Windows machine and on Apple silicon hardware, to compare with the SIMD blitter target (Q-19) | pending | passed, run R1: Apple M2, spike, 1440×960 pixels, three runs: median 1.27 to 1.29 ms dense, 0.51 ms typical | pending |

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
| MV-07-2 | HiDPI: with WP-08, a window at scale 1.25, 1.5 and 2.0 (per-monitor on Windows, Retina on macOS): text crisp, box-drawing lines continuous across cells, cursor and underline on whole pixels | pending | partial, run R1: scale 2.0 only: boxes continuous, no cut underline. By eye, and 1.25 and 1.5, pending | pending |
| MV-07-3 | Color emoji by eye with the system fonts (Noto Color Emoji `CBDT`, Apple Color Emoji `sbix`, Segoe UI Emoji `COLR`): single emoji, ZWJ family, flag, keycap, skin tone, each in two cells | pending | partial, run R1: family, flag, keycap, skin tone and single emoji in two cells each, scale 2.0. By eye pending | pending |
| MV-07-4 | A system family picked by name (DejaVu Sans Mono / Menlo / Consolas): regular, bold, italic and bold italic come from the family's own faces when installed | pending | passed, run R1: Menlo by name: four different faces | pending |

## UI and app (WP-08)

CI runs the UI logic headless (`ferrum-ui` tests: layout, titlebar, sidebar, keys, mouse, IME,
painting into a buffer) and the real `ferrum` driven by its test script (`FERRUM_TEST_SCRIPT`):
the latency harness, the reference scenario (`cargo xtask memcheck`) and the soak, on the three
OS (Linux under Xvfb). A person at
a display checks what only a window manager and a keyboard show. Start `ferrum` (it starts
`ferrumd`); on first launch it shows *Create your first project*.

| ID | Check | Linux | macOS | Windows |
|---|---|---|---|---|
| MV-08-1 | A real shell runs (macOS: run through the test script on the maintainer's Mac, `docs/evidence/wp08/shell.png`): type commands, `Ctrl+C` interrupts, `Ctrl+D` exits (the session shows as exited in the sidebar), colors and Unicode render; close and reopen `ferrum`: the session is still there with its screen (`FR-SESS-001/002`) | pending | passed, run R1: typing, `Ctrl+C`, colors, `Ctrl+D` (*exit 0* in the sidebar and a card), and the same shell and screen after opening `ferrum` again | pending |
| MV-08-2 | `vim` (macOS: started, edited and quit through the test script, `docs/evidence/wp08/vim.png`): insert, `Esc`, arrows, `:wq`; the alternate screen is restored; the wheel scrolls (alternate scroll) | pending | partial, run R1: all but the wheel | pending |
| MV-08-3 | `htop` (macOS: started and quit through the test script, `docs/evidence/wp08/htop.png`): refreshes, F-keys and arrows work, mouse clicks select rows (SGR mouse), `q` quits; resize the window while it runs: it redraws at the new size | pending | partial, run R1: all but the mouse | pending |
| MV-08-4 | Custom titlebar (`FR-UI-012`): drag moves the window, double-click maximizes and restores, minimize/maximize/close (Linux, Windows: close turns red on hover), right-click opens the window menu where the platform has one, 6 px edges and corners resize; macOS: traffic lights work over the transparent titlebar; `--native-titlebar` and *Titlebar style: Native* show the platform's titlebar instead | pending | pending | pending |
| MV-08-5 | IME (`FR-UI-016`): Japanese and Chinese input (ibus and fcitx5 on X11 and Wayland, macOS Kotoeri/Pinyin, Windows TSF): the composition shows underlined at the cursor, the candidate window sits at the cursor, committing types the text | pending | pending | pending |
| MV-08-6 | Keyboard layouts: macOS Option-as-Alt left/right/both/none (`terminal.option_as_alt`); Windows AltGr on German, Spanish and US-International layouts types `@ € \ { }` and is not a shortcut; Linux: shortcuts on a Cyrillic layout | pending | pending | pending |
| MV-08-9 | Kitty keyboard protocol: a kitty-protocol program (`kitten show_key -m kitty`) reports the expected codes, keypad keys included | pending | partial, run R1: the letters, `Ctrl+Shift+X`, `Shift+Tab`, an arrow, `F5` and `Esc` give the right codes. Keypad pending: needs its keys | pending |
| MV-08-7 | HiDPI (`FR-UI-013`, Q-36): at scale 1.25, 1.5 and 2.0 the chrome and the terminal text are crisp, 13 pt text is 13 logical px; moving the window to a monitor of another scale relayouts | pending | partial, run R1: scale 2.0 only. By eye, and another display, pending | pending |
| MV-08-8 | Status bar: project, branch (`.git/HEAD`), cwd (after changing directory, with shell integration), session count, and Ferrum's memory refreshing at most every 2 s with activity while visible, and not when minimized | pending | partial, run R1: project, branch, folder, sessions and memory are right and follow a change. How often it refreshes, and minimized, pending | pending |
| MV-08-10 | macOS window presenter (ADR 0029, Q-49). Steps: build `cargo build --release -p ferrum-daemon --bin ferrumd -p ferrum-app --bin ferrum`; start `target/release/ferrum`; run `ls -G /`, `printf '\e[41m red \e[42m green \e[44m blue \e[0m\n'` and `htop`; drag the window's corner to resize it; move it to a display of another scale (Retina and 1x) and back; minimize it and restore it from the Dock; run `yes` for a few seconds and stop it with `Ctrl+C`. Expected: the text and the prompt are upright (row 0 at the top, nothing mirrored); red, green and blue are those colors and the colors match the same commands on Linux or Windows; the window is opaque (nothing behind it shows through, including the titlebar area); after every resize, scale change and restore the content fills the window at the right size and sharpness; no torn frames while `yes` runs, and the CPU back to 0 % once it stops (Activity Monitor). Automated part: `ferrum-platform` `tests/present.rs` proves a surface the compositor reads is never written (a third surface only while both others are read, then the frame waits; `ferrum-app` `paint/retry.rs` spaces and bounds the retries), reads the shown `IOSurface` back and checks the format (`BGRA`), the order (row 0 first, left to right, blue green red alpha against the `softbuffer` frame), alpha `0xFF`, the opaque, geometry-flipped, top-left layer, and the layer following the view's size and scale; the composited window itself needs a person, the agents' session has no screen-recording permission | n/a | partial, run R1: the picture is upright with the right colors, also after a resize and fullscreen; after `yes` the processor time falls to 0.1 % for `ferrum` and 0.0 % for `ferrumd`. Another display, dragging, the Dock and torn frames pending | n/a |

## Projects and sidebar (WP-09)

The logic is tested headless (`ferrum-ui` `widgets/sidebar/tests.rs`, `window/sidebar_tests.rs`, the
overlay modules; `ferrum-daemon` `tests/projects.rs`); these rows need a person at a display.

| ID | Check | Linux | macOS | Windows |
|---|---|---|---|---|
| MV-09-1 | `AC-UI-01` in the window: double-click a project and a session, and `F2` on the row with the keyboard, rename in place (Enter keeps, Esc abandons, a click elsewhere keeps; a double-click on a header does not collapse it); drag a project header to reorder (2 px accent drop line), drag a session within its project and into another one; the same from the keyboard (`move_item_up`/`move_item_down`, `move_to_previous_project`/`move_to_next_project` on the focused row); close and reopen `ferrum`: names and order persist | pending | partial, run R2: by keys all of it: rename (Enter keeps, `Esc` abandons), order of projects and sessions, and a session moved to another project and back, also one of a folder the other lacks; names, order and the moved session's folder are there after `kill -9`. The mouse pending. Before: **fails**, run R1 (R1-6, R1-7): by keys, rename (Enter keeps, `Esc` abandons), order of projects and sessions work and names survive a restart of the daemon; moving a session to another project is refused without a word when it is in a folder the other has no equal of, and moving the focused one leaves the window without a focused pane. The mouse is pending | pending |
| MV-09-2 | Project menu (right-click, the `…` button, the Menu key or `Shift+F10` on a focused row): every item and every dialog control reachable with Tab and Shift+Tab, hover, pressed and focus looks; Change color/icon (swatch by arrows and Enter, `#rrggbb`, an emoji icon; two glyphs refused), Add directory, Open directories in new session with two roots, Duplicate layout, Close all sessions (nothing restarts) and Remove project ask first; against a protocol 1.2 daemon Add directory, Duplicate layout and Remove project show *(needs a newer daemon)* and do nothing; middle-click closes a session; the tooltip after 500 ms shows name, cwd, profile, PID and uptime | pending | partial, run R1: by `Shift+F10`: the seven items, *Change color/icon*, and *Open directories in new session* with two roots. The other dialogs, the mouse and the tooltip pending. Run R2: *Add directory* too, with *not a folder* beside a long path | pending |
| MV-09-3 | `AC-PROJ-01` in the window: create a project with two roots that are git repositories on different branches and the *Front + back* recipe; both sessions open in their roots, the sidebar shows the second session's branch chip (the first root's branch is the project's and is not repeated), a running command's hint and an exit code after `exit 3`; restart the daemon (`kill -9`) and the UI: the project, its sessions and its layout are back | pending | partial, run R1: both sessions in their roots, the second branch as a chip, exit code 3, and project, sessions and layout back after `kill -9`. The hint of a running command was not looked at | pending |
| MV-09-4 | Folder picker helper (ADR 0025, MV-S3-3): *Choose folder(s)…* opens the native dialog (xdg-portal under GNOME and KDE, `NSOpenPanel`, the Windows folder dialog) in the `ferrum --pick-folder` process, which prints the folders and exits; selecting two folders fills the dialog, Cancel adds nothing, a second *Choose* while one is open says to type the path; the UI process's memory is unchanged after the dialog closes; the helper's own memory with the dialog open | pending: needs a desktop session with the portal (the hosted runners have no display) | helper measured 2026-12-10 (maintainer Mac, Apple M2, release build, `NSOpenPanel` open 6 s then killed): peak RSS 48.0 / 48.1 MiB, `phys_footprint` 15 / 14 MB (2 runs); the dialog round trip with a selection is pending (a person picks) | pending: needs a person at the Windows dialog |
| MV-09-5 | Drop one and then two folders from the file manager (Finder, Explorer, a Linux file manager) on the sidebar: the new-project dialog lists them with their branches, a dropped file shows *not a folder*; a drop on the terminal area opens nothing (Q-46: macOS and Windows read the pointer at the drop; X11 uses the pointer's last place in the window; Wayland delivers no drop with `winit` 0.30.13) | pending (X11 only; Wayland: Q-46) | pending | pending |
| MV-09-6 | Empty state: with no project (empty data directory) the card shows; *Quick terminal* opens a shell in the *Scratch* project; Ctrl/Cmd+P finds projects and sessions by fuzzy name | pending | passed, run R1: card, *Quick terminal*, fuzzy search | pending |

## Splits and layouts (WP-10)

The logic is tested headless (`ferrum-project` `layout/edit/tests.rs`, `ferrum-ui`
`panes/tests.rs` and `window/pane_tests.rs`, `ferrum-app` `app/projects/tests/panes.rs`,
`ferrum-daemon` `tests/projects_files.rs`); these rows need a person at a display.

| ID | Check | Linux | macOS | Windows |
|---|---|---|---|---|
| MV-10-1 | `AC-UI-01` split: *Split right* and *Split down* (`Ctrl+Shift+D` / `Ctrl+Shift+E`, `Cmd+D` / `Cmd+Shift+D`) open a shell beside or below the focused pane, which then has the focus (accent border); in a pane too small for two panes of 10 columns × 3 rows the split is refused with a short shake of the border that never covers the text; with *animations* off or *reduced motion* on, the border turns the danger color instead until the next key or click, with nothing moving | pending | passed, run R1: both splits, focus, the refusal, and the still border without animations | pending |
| MV-10-2 | `AC-UI-01` resize: the pointer over a divider shows the resize arrow within 2 px of the 1 px line and the divider turns the accent color (not under an open dialog); dragging it resizes both panes live (each program redraws at its new size, `htop` in one of them) and stops at 10 columns or 3 rows; a double-click on it shares the space evenly (a drag followed by one click does not); `resize_pane_*` (`Ctrl+Shift+Left/Right/Home/End`, `Ctrl+Cmd+Shift+arrows`) moves it one cell and, held, stores once when let go; `equalize_panes` (`Ctrl+Shift+G`, `Ctrl+Cmd+Shift+E`) evens all | pending | partial, run R1: by keys: one cell each time, and *equalize*. The mouse pending | pending |
| MV-10-3 | `AC-UI-01` zoom: *Zoom pane* (`Ctrl+Shift+Z`, `Cmd+Shift+Enter`) makes the focused pane fill the terminal area with the sidebar still shown, and again restores the panes as they were; while zoomed, *Next session*, *Go to session* or a sidebar click on another pane's session ends the zoom and shows that pane focused | pending | partial, run R1: by keys; a click in the sidebar pending | pending |
| MV-10-4 | Keyboard navigation: *Focus pane* (`Alt+arrows`, `Cmd+Opt+arrows`) moves the accent border to the nearest pane that way; only that pane's cursor is solid (the others hollow); on macOS *Next / previous project* is `Ctrl+Cmd+Down / Up` (Q-40); `swap_pane_previous` / `_next` (`Ctrl+Shift+PageUp/PageDown`, `Ctrl+Cmd+Left/Right`) trades the focused pane with the previous or next one; `move_pane_*` (`Ctrl+Shift+H/J/K/L`, `Ctrl+Cmd+H/J/K/L`) moves it to that side of its neighbour that way | pending | passed, run R1: focus, hollow cursors, swap, move, next project | pending |
| MV-10-5 | Move a pane by drag and drop (`docs/09` §2, §4): drag a session from the sidebar over a pane: the left, right, top or bottom half (within `window.drop_edge_percent` of that edge), or the whole pane in its middle, is outlined in the accent; dropping splits the pane on that side with the session (a session already shown moves there) or swaps it into the pane; a session of another project moves into this one and lands there; opening the quick switch during the drag cancels it and drops nothing | pending | pending | pending |
| MV-10-6 | Persistence (`FR-PROJ-005`, `FR-SESS-008`): build a three-pane layout with a moved divider, quit `ferrum`, kill `ferrumd` (`kill -9` / Task Manager), start `ferrum`: the project opens with the same panes, sizes and sessions; with *Projects → restore last layout on launch* off it opens on one pane, and with the setting turned back on the stored layout is still there | pending | partial, run R1: three panes and their sessions back after `kill -9`; with the setting off one pane, on again all of them. The place of a moved divider pending: it is stored when the key is let go, which the script cannot do | pending |
| MV-10-7 | Session menu (Q-60), in a project of four panes: right-click, the `…` on hover and `Shift+F10` on a sidebar row open it with its shortcuts at the right; on a row that is not the focused one, *Zoom pane*, *Split right*, *Split down*, *Find*, *Rename* and *Close session* act on that row; *Hide pane* gives its space to the others while its program (`top`) goes on, and *Show beside the others* brings it back; with one pane *Zoom pane* and *Hide pane* are gray | pending | pending | pending |
| MV-10-8 | The `…` of a pane (Q-60): it shows at the top right of the pane under the pointer and goes with it; its tooltip has the name and the shortcut; a click opens the menu of that pane, also in `htop` or `vim` with the mouse on, which notice nothing; with the search open it is below the bar; while a pane is zoomed it stays without the pointer, and *Show all panes* brings the others back; text scrolls under it leaving no trace | pending | pending | pending |

## Selection, clipboard, drag and drop, links (WP-11)

The behavior is tested without a window (`ferrum-ui` `window/clipboard_tests.rs`,
`terminal/view/select_tests.rs`, `paste.rs`, `quote.rs`; `ferrum-daemon` `tests/clipboard.rs`;
`ferrum-app` `app/projects/tests/clipboard.rs`, `ipc/desk.rs`, `app/clipboard/links.rs`). What only
a person at a real desktop can see, with the system clipboard, a file manager and other programs:

| ID | Check | Linux | macOS | Windows |
|---|---|---|---|---|
| MV-11-1 | `FR-TERM-014`: drag selects along the text, a double-click a word (`/usr/lib/x.so` whole with the default word characters), a triple-click a whole wrapped line, Alt+drag a rectangle, Shift+click extends; dragging above or below the pane scrolls the history and keeps selecting, and stops when the button is let go; the selection stays on its text while output scrolls; in `htop` (mouse tracking) a click goes to the program and Shift+drag selects | pending | pending | pending |
| MV-11-2 | `FR-UI-009`: *Copy* (`Ctrl+Shift+C` / `Cmd+C`) then *Paste* (`Ctrl+Shift+V` / `Cmd+V`) into another app and back, including CJK and emoji; with *copy on select* the clipboard changes at the mouse release; with *smart copy*, `Ctrl+C` copies a selection (held down, it does not send SIGINT after it) and sends SIGINT without one; on Windows `Ctrl+V` pastes at the shell prompt, with *smart copy* on or off, and reaches a full-screen `vim` as `^V`; on Linux and macOS it always reaches the program (`docs/14` Q-51); copy, cut and paste work in the project name, the directory path, the quick switch and the sidebar rename | pending | pending | pending |
| MV-11-3 | `docs/11` §5: Linux — a selection is in the primary selection (middle-click in another app pastes it) and the middle button pastes the primary selection into the terminal (X11; Wayland with a data-control protocol: Sway, KDE Plasma; GNOME through XWayland); Windows — right-click pastes with no selection and copies (and ends) a selection; macOS — neither | pending | n/a | pending |
| MV-11-4 | `AC-SEC-01` (`docs/10` §3 item 2): paste `echo a` then a newline then `echo b` at a `bash` prompt with bracketed paste on: both lines appear at the prompt, nothing runs before Enter; in `cat` (no bracketed paste) the confirmation dialog asks "Paste 2 lines?" (Enter pastes, Esc cancels); a text with `ESC[201~` in it pasted into `bash` does not run its tail; a 2 MB paste asks with its size, a 4 MB one is refused with a status-bar notice | pending | passed, run R1: in `zsh` (the system `bash` is 3.2 and has no bracketed paste): nothing runs before Enter, the dialog of 2 lines, the tail after `ESC[201~` does not run, 2 MB asks, 4 MB is refused | pending |
| MV-11-5 | `AC-UI-02` drop: drag a file with a space, a quote and `$` in its name from the file manager (Files / Finder / Explorer) onto a pane: its quoted absolute path is inserted at the prompt (POSIX quotes in `bash`/`zsh`, the fish form in `fish`, PowerShell quotes in `pwsh`, double quotes in `cmd`); `ls` on it works; several files at once arrive on one line separated by spaces; on X11 a drop lands in the pane under the pointer; on Wayland nothing is received (`docs/11` §5, `docs/14` Q-46) | pending | partial, run R3: the quoting only, with the path of a pasted image, which shares it: `zsh`, `fish` and `env fish` read a folder with quotes, spaces, `\`, `$` and `;` in its name as it is. A real drop, of one file and of several, pending | pending |
| MV-11-6 | `AC-UI-02` image: copy an image (a screenshot to the clipboard), paste in a pane: a path `<runtime dir>/clips/<ms>.png` is inserted, quoted, and the file opens as that image, mode 0600 (Unix); with *paste images* off nothing is pasted; the clip is gone after quitting the UI and letting the daemon exit | pending | partial, run R2: path, mode 0600 and the same pixels; off pastes nothing; the clip goes when the daemon ends by itself, by SIGTERM, SIGINT and SIGHUP, and at the next start after `kill -9`. In a folder of `terminal.clips_dir` it stays after the end and the next start, and goes at a start once 25 hours old. A real screenshot pending. Before: **fails**, run R1 (R1-1): the path, the mode 0600 and the image are right, off pastes nothing, and the clip goes when the daemon ends by itself; but it stays when the daemon is ended by a signal, as in a logout. A real screenshot pending | pending |
| MV-11-7 | `AC-SEC-01` (`docs/10` §3 item 4): `printf '\e]52;c;aGVsbG8=\a'` sets the clipboard to `hello` with a status-bar notice (write-only, default); with the OSC 52 policy *deny* nothing changes; `printf '\e]52;c;?\a'` gets no answer by default, and with *ask* a dialog asks (run it after a `sleep 3` and type `ls`, Tab, Enter as it comes up: nothing is allowed and nothing reaches the shell; a second later, a letter denies it); *Allow* answers the program with the clipboard (Windows: ConPTY does not pass the read on, so no dialog) | pending | passed, run R1: *deny*, write only, *ask*, and the letter that is ignored in the first second. `ls` typed exactly as the dialog comes up was not hit | pending |
| MV-11-8 | `FR-TERM-016` (`docs/10` §3 items 6, 7): hovering `https://example.com` printed by `echo` and an OSC 8 link (`printf '\e]8;;https://example.com\e\\link\e]8;;\e\\'`) shows the URL in the status bar; holding `Ctrl` (`Cmd`) underlines it and a click opens the browser; a URL longer than the pane is underlined on all its rows and opens whole from any of them, also after a resize and scrolled back, while two URLs exactly as long as the pane, printed one per line, stay two links; an `ssh://` link does not open and the status bar says why; `src/main.rs:12:5` printed in a project opens that file in `$EDITOR` (the default template `{editor} {file}` gives no line), and at the line and column with `terminal.editor_command = ["code", "--goto", "{file}:{line}:{col}"]`; with `$EDITOR` unset the status bar says so; `file:////server/share/x` does not open (Windows: no network access) | pending | partial, run R1: by `Cmd+Shift+Y`: the target in the status bar, `ssh://` refused with its reason, `src/main.rs:12:5` opened by `editor_command` with file, line and column, and *$EDITOR is not set*. Hover, click, browser and wrapped links pending | pending |
| MV-11-9 | Clipboard ownership: copy in Ferrum, quit the UI, paste elsewhere (Linux: the clipboard may vanish with the UI, `docs/11` §2); the daemon keeps running; Linux (`docs/14` Q-50), on X11, Sway or KDE Plasma, and GNOME: copy in Ferrum, stop the daemon (`pkill -STOP ferrumd`, then `pkill -KILL ferrumd`): the text still pastes elsewhere each time; copy and paste over 1 MB both ways with another program; stop the program that owns the clipboard (`kill -STOP`) and paste in Ferrum: typing goes on and within 5 s the status bar says the clipboard could not be read; `ps -T` lists only the main and the `ipc` thread throughout | pending | n/a | n/a |
| MV-11-10 | *Open link* (`FR-TERM-016`, Q-54): with several links on the screen `Ctrl+Shift+Y` (`Cmd+Shift+Y`) underlines the last one and shows its target in the status bar, again the one before, and after the first the last again; `Enter` opens it and the shell gets no new line; `Esc` cancels; typing, a click or new output ends it; with no link the status bar says so | pending | partial, run R1: order, target, `Esc` and *No link in this pane.*; Enter opened a file link. Opening the browser pending | pending |
| MV-11-11 | `docs/09` §5: paste an image, close every UI and leave one session running, put the computer to sleep, wake it more than 24 h after the paste: the file is gone from the clips directory within seconds of waking, with nothing typed. Shorter: set the file's date to 23 h 50 min ago (`touch -d`/`touch -t`), connect a UI once and quit it (the daemon looks then), sleep for 15 minutes, wake: gone | pending | pending | pending |

## X11 presenter

| ID | Check | Linux | macOS | Windows |
|---|---|---|---|---|
| MV-X11-1 | (`AC-MEM-05`) On a real X11 desktop with a compositor, at scale 1 and at scale 2: run `yes` in a pane for five minutes (more than 8 192 frames, so the presenter is renewed), then stop it and type. No flicker, no black or stale frame at any moment, and the last line typed is shown. Repeat while resizing the window | pending | n/a | n/a |

## Search, prompts and shell integration (WP-12)

| ID | Check | Linux | macOS | Windows |
|---|---|---|---|---|
| MV-12-1 | `FR-TERM-015`, `docs/09` §5: *Find* opens the bar at the focused pane's top right; typing tints the matches and shows the newest; `Enter`, `Shift+Enter`, the arrows and the buttons step and wrap; the case and regular-expression toggles search again; on Linux and Windows each of `Ctrl+Shift+F3`, `F2`, `A`, `R` and `M` reaches Ferrum (no desktop takes it); `(` with the expression toggle on says "Invalid expression"; a word that is not there says "No results"; the bar looks right at 100 % and 200 %, over a light and a dark program, and on a pane too narrow for it | pending | partial, run R1: count, steps, case, *Invalid expression*, *No results*, marks, at 200 %. 100 %, a light program and a narrow pane pending | pending |
| MV-12-2 | Search while `yes` or a build prints: the matches stay on their text, the count grows, typing stays fluid; in `less` or `vim` only the screen is searched; an IME composes in the bar | pending | partial, run R1: the count grows while lines come (11, then 111), the matches stay on their text, and in `less` only the screen is searched. IME pending | pending |
| MV-12-3 | `docs/09` §5 scrollbar: thin, over the pane's right padding, appears on scroll and on hover and goes about a second later; it does not appear on output alone; it comes on hover in a session that was never scrolled; while it stays, new prompts get their marks and evicted ones go; matches in yellow and prompts in the accent; the thumb drags to both ends; the *scroll to bottom* chip comes when output arrives while scrolled up | pending | partial, run R1: the bar comes on scrolling, yellow and accent marks, *Scroll to bottom* when output comes. Hover, drag and the time it stays pending | pending |
| MV-12-4 | `FR-TERM-009` prompt jumps: `Ctrl+Shift+Up/Down` (`Cmd+Up/Down`) after several commands, after a resize and past 10 000 lines; with integration off the status bar says there are no marks | pending | partial, run R1: also after a resize, and the notice with integration off. Past 10 000 lines pending | pending |
| MV-12-5 | `FR-SESS-005` with shells the maintainer's Mac does not have: bash 4.4 or later (with a list `PROMPT_COMMAND` on 5.1), fish 4.x, `pwsh` 7 and Windows PowerShell 5.1: the user's prompt (starship, oh-my-posh), key bindings and `$?` are as without Ferrum; `Enter` on an empty line adds no exit status; the startup files are unchanged. `tests/shell_integration/` covers bash, zsh with powerlevel10k, fish and `pwsh` 7 in CI | pending | partial, run R1: fish 4.10 with starship: prompt, `$?` and startup files as without Ferrum. bash 4.4 or later and `pwsh` pending: not installed | pending |
| MV-12-6 | `docs/11` §2 cwd fallback: with integration off, change to `/tmp` in a shell that sends no OSC 7, then focus another session and come back: the status bar shows `/tmp`, and after a daemon restart the session starts there | pending | n/a | n/a |

## Export and import (WP-14)

Tested without a window: `ferrum-app` `transfer/tests.rs` (`AC-DATA-01` between two temporary homes
on one system, with real daemons), `ferrum-daemon` `tests/transfer.rs`, `ferrum-ui`
`overlay/export.rs`, `overlay/import/tests.rs`. Use a test account, or `FERRUM_CONFIG_DIR`,
`FERRUM_DATA_DIR`, `FERRUM_STATE_DIR` and `FERRUM_RUNTIME_DIR` set to empty directories.

| ID | Check | Linux | macOS | Windows |
|---|---|---|---|---|
| MV-14-1 | `AC-DATA-01`: change a setting, a keybinding and a theme, make two projects with a split layout, *Export to a file* (`Ctrl+Shift+X` / `Cmd+Shift+E`) with every content but the history; copy the `.ferrum` file to another OS and *Import from a file* (`Ctrl+Shift+I` / `Cmd+Shift+I`) there with *Replace*: after the folders are said, the projects appear with their names, colors, order, layouts and sessions, and after a restart the settings, keybindings and theme are the exported ones. Each column is the OS that imports | pending | partial, run R1: this Mac to a second home on it: projects, order, layouts, theme and settings came. No keybinding was changed; another OS pending | pending |
| MV-14-2 | Path remapping (`FR-DATA-003`): the import asks for each project folder that is not on this computer (a `C:\...` one on Unix, a `/home/...` one on Windows); *Browse...* opens the native folder dialog; the sessions start in the folders given | pending | partial, run R1: the missing folder is asked for and the sessions start in the new one. *Browse...* pending | pending |
| MV-14-3 | Terminal history (`FR-DATA-002`, `docs/10` §4): the export dialog says the archive holds none until it is chosen, then warns that it can hold secrets; with it, the imported sessions show the old output above a new prompt, colors included (Windows: ConPTY repaints the screen at start, check that the history is above it and not lost) | pending | passed, run R1: the two notices, and the old output in color above the new prompt | pending |
| MV-14-4 | *Merge* and *Replace*: a merge keeps the settings and projects here and adds the missing ones; a replace with open sessions names the projects and the sessions it closes, with *Cancel* focused, and the dialog then names the backup directories, which hold the old files | pending | passed, run R1: but a merge makes a second project named *Scratch* | pending |
| MV-14-5 | Native archive picker: *Browse...* in the import dialog opens the system's file dialog showing `.ferrum` files only; cancelling it leaves the dialog as it was | pending | pending | pending |
| MV-14-6 | Responsiveness: while a large export with history and a large import run, typing in a pane and `htop` stay smooth; `Esc` during an export stops it and leaves no file; quitting during an import leaves, at the next start, either everything imported or nothing; ending `ferrumd` during an import with the window open does so at once, the dialog says which, and a `settings.toml` edited meanwhile is in place or in `changed-...` | pending | partial, run R1: `Esc` during an export leaves no file; quitting 0 to 20 frames into an import left everything or nothing at the next start in 7 of 7 runs, and ending `ferrumd` in 3 of 3, with the dialog saying which. A changed `settings.toml` and typing beside a large archive pending | pending |
| MV-14-7 | The review (`docs/10` §1): import an archive with a profile, an editor command, `osc52 = "ask"` and a project recipe with a command: each is listed with its value above *Import*, also when the list is longer than the window (`Page Down` reaches all of it without the mouse); *Merge* and *Replace* list what each brings; afterwards the imported sessions run the imported profile's program and the dialog says what applies when | pending | passed, run R2: profile, default profile, editor, OSC 52 and the command of a recipe are listed; in a window 420 high `Page Down` reaches the last; `Tab` and `Shift+Tab` stop on every control and bring it into view; a session of the archive runs the profile's `/bin/bash`, and the dialog says what applies when. Before: **fails**, run R1 (R1-3): everything is listed, `Page Down` reaches it and the profile runs; but `Tab` skips the controls out of view | pending |

## Images and advanced protocols (WP-15)

The behavior is tested without a window (`ferrum-vt` `tests/images.rs`, `tests/kitty_graphics.rs`;
`ferrum-daemon` `server/tests/images.rs`; `ferrum-render` `paint/image/tests.rs`; `ferrum-ui`
`terminal/images/tests.rs`, `panes/images/tests.rs`). What needs a person and real programs:

| ID | Check | Linux | macOS | Windows |
|---|---|---|---|---|
| MV-15-1 | `FR-TERM-012`: `kitten icat --transfer-mode stream photo.png` (a file under 1 MiB) shows the photo undistorted at scale 1.0 and 2.0; text printed after it starts below; it scrolls into the history and back; *Font bigger* keeps it on the same cells; `kitten icat --clear` removes it; `clear` removes it | pending | partial, run R1: scale 2.0. Scale 1.0 pending | pending |
| MV-15-2 | `FR-TERM-013`: `img2sixel photo.png` and `chafa -f sixel photo.png` show the photo with its colors; `vim` opened and closed after it leaves the image where it was; typing over it removes the cells typed on | pending | partial, run R1: `img2sixel` is right. `chafa` not installed | pending |
| MV-15-3 | `FR-TERM-009`: iTerm2's `imgcat photo.png` (a PNG file under 1 MiB; it sends `MultipartFile`) shows the photo; `imgcat photo.jpg` and a PNG file over 1 MiB show nothing and print no garbage | pending | passed, run R1: files made for it | pending |
| MV-15-4 | One pane prints images in a loop (`while :; do img2sixel photo.png; done`) while another one is typed in: typing stays fluid, and the memory in the status bar stays within the image cache (3 MB by default) of what it was | pending | passed, run R1: `ferrum` 42 MB (35 to 52 MB with text in a loop instead), `ferrumd` 4.3 MB (2.7 MB); 60 keys typed beside it took 8.1 ms in the middle and 15.7 ms at most | pending |
| MV-15-5 | `FR-TERM-007`: `nvim` scrolling a large file and `tmux` redrawing show no half-drawn frame | pending | partial, run R1: `nvim` and `tmux` were right in every picture, but a picture between two frames proves little. By eye pending | pending |
| MV-15-6 | Undercurl and colored underlines (`docs/12` WP-15): `printf '\e[4:3;58:2::255:80:80mcurl\e[m \e[4:2;58:5:4mdouble\e[m \e[4:4mdots\e[m \e[4:5mdashes\e[m\n'` at scales 1.0, 1.5 and 2.0; a red wave, a blue double line, dots and dashes, none cut | pending | partial, run R1: scale 2.0: all right and none cut. Scale 1.0 and 1.5 pending | pending |
| MV-15-7 | Kitty keyboard: `kitten show-key -m kitty` reports Caps Lock, Num Lock, the media keys, and left and right modifiers with their own codes | pending | pending: needs the keys themselves | pending |
| MV-15-8 | Windows (ConPTY repaints after a resize): with more lines than the window and a sixel and a kitty image among them, one in the history and one on the screen, make the window lower, narrower, both at once, and larger again: each image stays beside the line it was printed with | n/a | n/a | pending |

## Settings (WP-13)

The behavior is tested without a window (`ferrum-config` `theme/import/tests.rs`; `ferrum-ui`
`overlay/settings/tests.rs`, `strings/settings/tests.rs`; `ferrum-app` `ipc/settings/tests.rs`,
`app/projects/tests/settings.rs`). What needs a person:

| ID | Check | Linux | macOS | Windows |
|---|---|---|---|---|
| MV-13-1 | `docs/09` §8: every section of the settings at scale 1.0 and 2.0: no text cut or overlapping, the focus ring visible on every control with `Tab` alone; each change shows at once behind the panel | pending | partial, run R2: the ten sections at scale 2.0 have no cut text, and the ring stays in the field after Enter in *Import theme*. The ring was seen on the controls visited, not on each one. Scale 1.0 pending. Before: **fails**, run R1 (R1-2): the ten sections at scale 2.0 have no cut text; the focus ring is lost after Enter in *Import theme*. Scale 1.0 pending | pending |
| MV-13-2 | `FR-UI-008`: *Import theme*, *Browse...* opens the system's file dialog; a real theme of Alacritty, iTerm2, Windows Terminal, Kitty and base16 is imported, listed with its preview and, when chosen, colors the panes and the chrome at once | pending | partial, run R1: a theme of each of the five formats, written for the check, imported by its path, listed and applied. *Browse...* and downloaded themes pending | pending |
| MV-13-3 | `FR-UI-014`: the shortcut editor captures real keys, `AltGr` and, on macOS, Option included; keys already taken name their command and ask; *Import* and *Export* open the system's dialogs | pending | partial, run R2: *Import* by a typed path asks with *Press again to import* and imports at the second Enter; the new shortcut works at once. Real keys, taken keys and the dialogs pending | pending |
| MV-13-4 | `FR-SESS-004`: the shells of this computer are offered as profiles; on Windows also Git Bash and each WSL distribution, and a session of each starts | pending | passed, run R1: bash, csh, dash, ksh, sh, tcsh, zsh and fish are offered, and a session of each starts and runs a command | pending |
| MV-13-5 | `FR-TERM-018`: `printf '\a'` flashes, or flashes and sounds, as set, at most four times a second; with the window unfocused the taskbar or Dock asks for attention when the setting is on (no sound on Wayland) | pending | partial, run R1: the flash. Sound, rate and Dock pending | pending |
| MV-13-6 | Titlebar custom to native and back while the window is open: the window keeps its place, and its buttons work | pending | pending | pending |
| MV-13-7 | Closing with sessions running, by the titlebar button and the system's shortcut: the question shows; *Keep running* finds them at the next start, *End sessions* leaves none. *Quit*: MV-16-1 | pending | pending | pending |
| MV-13-8 | *Open config folder*, *Open log*, *Check now* and the third-party notices open in the system's file manager, viewer or browser; *Copy diagnostics* copies no name or path | pending | pending | pending |
| MV-13-9 | `FR-TERM-019`: with a font that has ligatures (Fira Code, Cascadia Code) and *Ligatures* turned on in Appearance, `->`, `!=` and `===` are drawn joined at scale 1.0 and 2.0; the cursor over them shows each character, selecting one cell copies one character, and turned off nothing is joined | pending | pending: no font with ligatures installed | pending |
| MV-13-10 | *Settings* in the sidebar opens the settings with the native titlebar and the narrow sidebar; a startup recipe changed there is what the project opens with when it has no session | pending | partial, run R1: a command added to a recipe runs when the project opens with no session. *Settings* was opened by its shortcut, not by a click, with the native titlebar and the narrow sidebar | pending |

## Several windows (`FR-UI-018`)

Tested without a window: `ferrum-app` `app/projects/tests/windows.rs`; with real windows, driven by a
script: `ferrum-daemon` `tests/ui_windows.rs` (`cargo xtask memcheck`). What needs a person:

| ID | Check | Linux | macOS | Windows |
|---|---|---|---|---|
| MV-WIN-1 | *New window* (`Ctrl+Shift+S` / `Cmd+N`) opens beside the window and has the keyboard; with *Open projects in: New window* the sidebar, the quick switch, the recent projects and *New project* open one each | pending | partial, run R1: *New window*, and with *New window* chosen, *New project* and the quick switch. The sidebar and the recent projects pending | pending |
| MV-WIN-2 | Choosing a project that another window shows brings that window to the front with the keyboard, also when it was minimized or on another desktop; on Wayland the compositor marks it as wanting attention instead | pending | partial, run R1: the quick switch brings the other window to the front with the keyboard. Minimized and on another desktop pending | pending |
| MV-WIN-3 | Each window has its own entry in the taskbar, Dock and window list with its project's name; the bell asks for attention in the window of its project only | pending | pending | pending |
| MV-WIN-4 | macOS: `Cmd+backquote` goes through the windows; none opens as a tab with *Prefer tabs: Always*, also in fullscreen; *Quit*: MV-16-1 | n/a | pending | n/a |
| MV-WIN-5 | Two windows on displays of different scale: text and sizes are right in both, also after moving one across; images can be less sharp in one, as the daemon knows one cell size | pending | pending | pending |
| MV-WIN-6 | Switching the titlebar (custom, native) with two windows: both keep their place and what is open, and the one with the keyboard keeps it | pending | pending | pending |
| MV-WIN-7 | An archive opened for import and not imported: after closing the last window, *Quit*, and on macOS *Quit* in the Dock and a logout, the data directory has no `.transfer-*` directory a few seconds later, and the exit takes no longer than without one | pending | partial, run R1: an archive opened and left, then the end of the app: no `.transfer-*` 4 s later, in 2 of 2 runs. The close button, *Quit* in the Dock, a logout and the time it takes pending | pending |

## Platform polish (WP-16)

Tested without a window: `ferrum-app` `menu/tests.rs`, `keys.rs`, `window/option.rs`, `app/projects/tests/windows.rs`,
`frames.rs` and `menus.rs` beside it, `tests/windows_manifest.rs`; `ferrum-platform` `window_manager/tests.rs`,
`secure_input.rs`; `ferrum-ui` `window/tests.rs`, `window/menu_bar_tests.rs`. With a real window, in CI only as it opens over
what the user does: `ferrum-app` `tests/real_window.rs`.
What needs a person or the system:

| ID | Check | Linux | macOS | Windows |
|---|---|---|---|---|
| MV-16-1 | `Cmd+Q` and *Ferrum, Quit Ferrum* with two windows and sessions running: with *Ask* one question for all, with *Always* and *Never* none; *Never* leaves no session. *Quit* in the Dock and a logout: the size, place and recent projects are kept, *Never* ends the sessions and *Ask* keeps them. Elsewhere *Quit Ferrum* in the command palette does the same | pending | partial, 2026-12-24 (macOS 27, the real app driven through System Events: `Cmd+Q`, the menu, *Ask* with two windows, *Never*, and the system ending the app); logout pending | pending |
| MV-16-2 | macOS menu: *About* shows the version; *Settings*, *Copy*, *Paste*, *Select All* (in a text input) and *Minimize* act, also after their shortcuts were changed in the settings, which the menu then shows; a shortcut being chosen can be `Cmd+C`; in the pass-through mode (from the palette: macOS takes `Cmd+Opt+Esc` for *Force Quit*) every key goes to the program (`cat -v` or a TUI), `Cmd+Q`, `Cmd+H` and `Cmd+M` too, and a clicked item still acts. The status bar says that the mode is on, and a click there ends it. With a dialog open *Minimize* and *Quit* act, and cancelling the question of *Quit* gives the dialog back. With *About* in front the items of *Edit* and *Minimize* are disabled | n/a | partial: *Settings*, *Minimize* | n/a |
| MV-16-3 | `Ctrl+Cmd+F`: the titlebar's title is at the left edge in fullscreen and after the traffic lights once out of it, with one and two windows, also through the green button | n/a | partial: by the shortcut, one window | n/a |
| MV-16-4 | `terminal.option_as_alt` `both` (then `left`, `right`): `cat -v` shows `^[e`, `^[n`, `^[u`, `^[i` and `` ^[` `` for Option with those keys at the first press; with `none`, Option+e then e types an accent | n/a | partial: `both` with e and n | n/a |
| MV-16-5 | Windows: Task Manager, Details, column *DPI Awareness* says *Per-Monitor (v2)* for `ferrum.exe`; dragging the window between displays of 100% and 150% keeps the text sharp and the size right | n/a | n/a | pending |
| MV-16-6 | Windows, with `LongPathsEnabled` = 1 in the registry (`HKLM\SYSTEM\CurrentControlSet\Control\FileSystem`): a project in a folder whose path has over 260 characters opens, shows its branch, and an export into it works | n/a | n/a | pending |
| MV-16-7 | Windows: started from the Explorer, `ferrum.exe` opens no console window, and the folder picker, an export and an import work; the window has the system's shadow and no light line at its top; `Win+Z` and dragging to an edge snap it (the snap menu over the maximize button does not show, `docs/11` §4.1) | n/a | n/a | pending |
| MV-16-8 | Windows: `AltGr` on German (`@ { [ ] } \ ~`), Spanish (`@ # \ [ ] { }`) and US-International layouts types the character, also in the settings' search; `Ctrl+Alt+Down` is still *Next project* | n/a | n/a | pending |
| MV-16-9 | X11, one at a time: under i3, bspwm, awesome, xmonad (its default configuration) and, through XWayland, Hyprland the windows open with the window manager's own frame and no titlebar of Ferrum; under GNOME, KDE Plasma and Xfce with Ferrum's titlebar, whose drag, edges and window menu work. A server with no window manager keeps Ferrum's titlebar | pending | n/a | n/a |
| MV-16-10 | Wayland (GNOME, KDE Plasma, Sway): `ferrum` is the app id (`swaymsg -t get_tree`, or `lg` on GNOME); on X11 `xprop WM_CLASS` says `"ferrum", "ferrum"`; with the `.desktop` file of WP-18 the icon shows | pending | n/a | n/a |
| MV-16-11 | IME: MV-08-5 again, and in each text input (search, settings, quick switch); on Wayland on-screen keyboards show their terminal layout | pending | pending | pending |
| MV-16-12 | Primary selection (MV-11-3) between Ferrum and another program, on X11 and Wayland, with two windows open | pending | n/a | n/a |
| MV-16-13 | *Ferrum, Secure Keyboard Entry*: unchecked at launch. Checked, `ioreg -l -w 0 \| grep SecureInput` names Ferrum's process while its window has the keyboard, and not with another app or *About* in front, after unchecking it, after *Quit*, nor after `kill -9` | n/a | partial: launch, checked, another app, `kill -9` | n/a |
| MV-16-14 | With *Never* and `ferrumd` stopped (`kill -STOP`), *Quit* in the Dock ends Ferrum within about 2 s and keeps its size and place. After `kill -CONT` the sessions end; if they could not be ended, the status bar says so at the next launch | pending | partial: all but the notice, ended with `NSRunningApplication` instead of the Dock | pending |
| MV-16-15 | `NFR-PERF-06`, a minimized window on Wayland (GNOME, KDE Plasma, Sway's scratchpad): no compositor tells a program of it. With the default settings and nothing running, minimize Ferrum by its button and leave it for 30 s: `grep ctxt /proc/$(pgrep -x ferrum)/task/*/status` twice, 10 s apart, has the same numbers. If they grow, the window kept the keyboard and its cursor blinks unseen: note the compositor | pending | n/a | n/a |
| MV-16-16 | The same on X11 under GNOME and KDE Plasma, and the window shows its session at once when it is restored, also by a *restore all* that leaves the keyboard elsewhere (CI has `openbox` only) | pending | n/a | n/a |
| MV-16-17 | Two Ferrums on one session (`ferrum` started twice), windows of different sizes: the session has the size of the one clicked last; resizing the other changes nothing; closing the one clicked last gives the other its own size at once | pending | partial, run R1: the size follows the Ferrum typed in, and goes back to the other when one closes. A click pending | pending |

## Packages and updates (WP-18, ADR 0030)

The updater is tested without a network, against a key made by the test (`ferrum-app` `src/update/`). `release.yml`
has only had dry runs. A dry run (*Run workflow*) makes the packages these rows need. For the update rows, build two
versions with a test key in `packaging/minisign.pub`, never committed.

| ID | Check | Linux | macOS | Windows |
|---|---|---|---|---|
| MV-18-1 | `release.yml` by hand ends well, publishes nothing, and its artifacts `files`, `signatures` and `notes` have the 20 files of the packages, the SBOM, the sums, a signature of each and the notes | pending | pending | pending |
| MV-18-2 | `AC-DIST-01`: each package installs on a clean system, Ferrum starts from the menu or Finder with its icon, a session works, and removing it leaves only the user's data | pending | partial, run R1: the `.dmg` of `cargo xtask dist` opens, its app is copied to another folder, its signature (ad hoc) is valid, and a session works. `/Applications`, the icon and removing it pending | pending |
| MV-18-3 | A downloaded, unsigned package opens after the steps of `docs/user/install.md` | n/a | pending | pending |
| MV-18-4 | An update from one version to the next: the notice, the next start shows the new version and says so, and the sessions are still there | pending | pending: needs a published and signed version to update to | pending |
| MV-18-5 | The same with the AppImage, on a system without `libfuse2`; the daemon still runs after the window is closed and the image replaced | pending | n/a | n/a |
| MV-18-6 | The same in `/Applications`: macOS does not stop Ferrum from changing itself (App Management) and opens it afterwards without a warning | n/a | pending | n/a |
| MV-18-7 | The same with the `.zip` while `ferrumd.exe` runs; the next update removes the file that was moved away | n/a | n/a | pending |
| MV-18-8 | The `.msi`: for the user without administrator rights; for everyone with `ALLUSERS=1 MSIINSTALLPERUSER=""`; *Add to PATH*; an upgrade while the daemon runs; x86_64 and aarch64 | n/a | n/a | pending |
| MV-18-9 | `TERM=xterm-ferrum infocmp` works after installing the `.deb`, `.rpm` | pending | n/a | n/a |
| MV-18-10 | Homebrew, Scoop, winget and AUR accept the filled manifests (`brew audit --cask`, `winget validate`, `makepkg`); Ferrum installed by them only tells about a new version | pending | pending: needs a published version and all the packages; `cargo xtask dist manifest` refuses on one system alone | pending |
| MV-18-11 | With the accounts: the Developer ID and Authenticode steps of `docs/release/signing.md` | n/a | pending | pending |

## Ended sessions, a daemon that goes away, files set aside

| ID | Check | Linux | macOS | Windows |
|---|---|---|---|---|
| MV-GAP-1 | `exit 3` in one of two panes: its text is dimmed and a card below it says *Process exited (code 3)*; *Restart* by mouse, by `Ctrl+Shift+Enter` (`Cmd+Shift+R`) and through the chrome's focus starts the shell with the history above it | pending | partial, run R1: card, dimmed text, and restart by its keys. Mouse and chrome focus pending. Before: partial, 2026-12-24: the card and the restart by its keys | pending |
| MV-GAP-2 | A profile whose command does not exist: the card shows the reason and the command, *Edit profile* opens that profile, and *Retry* works once it is corrected | pending | passed, run R1: *Retry* by `Cmd+Shift+R`. Before: partial, 2026-12-24: the card | pending |
| MV-GAP-3 | End `ferrumd` from another terminal: the windows keep their text under *Reconnecting…*, typing does nothing, and the sessions come back in their directories | pending | partial, run R1: the text stays under *Reconnecting...* and the sessions come back in their folders. Typing meanwhile pending. Before: partial, 2026-12-24: the sessions come back | pending |
| MV-GAP-4 | Write `x` into `settings.toml` and start: a card at the bottom right names the file and its backup, *Open backup folder* opens the folder, and *Dismiss* closes the card; `sleep 5` in a shell with integration makes its dot beat once a second, and `printf '\033]9;4;1;42\007'` shows *42%* in the sidebar | pending | partial, run R1: card, *Dismiss*, the dot and *42%*. *Open backup folder* pending. Before: partial, 2026-12-24: the dot and *42%* | pending |

## User documentation (WP-19)

The pictures in `docs/images/` come from the real app on macOS, in a debug build with folders of its own
and an invented project. To take them again after a visible change:

1. Build both programs and make a short folder with `c`, `d`, `s`, `r` (mode 0700) and `home`, as in
   `CONTRIBUTING.md`. In `home` put a `.zshrc` with a prompt without user or computer name, and a small git
   repository.
2. Start `ferrum` with `env -i`, `HOME` at that `home`, `SHELL`, `PATH=/usr/bin:/bin`, the four
   `FERRUM_*_DIR` variables and `FERRUM_TEST_SCRIPT` at a script with `resize 1280 760`, the steps, and
   `snapshot <file>.bmp`. Take one more snapshot before each one you keep: it lets the window settle. Do
   not touch the keyboard meanwhile: the window has it.
3. Convert with `sips -s format png` (macOS) and reduce the colors (`ffmpeg` with `palettegen` and
   `paletteuse=dither=none`). Look at each picture for names, paths and stray keys. The titlebar buttons of
   macOS are drawn by the system and are not in them.

| ID | Check | Linux | macOS | Windows |
|---|---|---|---|---|
| MV-19-1 | A person new to Ferrum follows `docs/user/install.md` and `quick-start.md` on a clean computer and needs nothing else | pending | pending | pending |
| MV-19-2 | The table *Differences between systems* of `docs/user/compat.md` is what happens | pending | partial, run R1: menu bar, image sizes and a project shown in another window are as told. The rest by its own rows | pending |
| MV-19-3 | The folders of `docs/user/install.md` are where the files are, and portable mode writes nowhere else | pending | passed, run R1: with a home of its own the files are in the two folders told; in portable mode everything is beside the programs and nothing in the home or the temporary folder | pending |

## Release gates that no job runs (`docs/08` §5 and §6)

Before a release, on the commit that is released. The other lines of `docs/08` §5 are measured in CI, or have a
row above.

| ID | Check | Linux | macOS | Windows |
|---|---|---|---|---|
| MV-GATE-1 | `AC-MEM-04`: `cargo xtask memcheck --hidpi` on a display at 1.5 or more, with the window in view until it ends | pending | passed, run R1: scale 2.0, `cargo xtask memcheck --hidpi`: 48 416 280 bytes in total, 27 680 280 without the surface (limit 42 MB) | pending |
| MV-GATE-2 | `AC-PERF-01`, `AC-PERF-04`, `AC-PERF-05` and the scrolling of `docs/03` §4 at their targets: `cargo xtask latency`, `flood`, `startup` without `--against` and `scroll` without `--against`, on a computer on mains power that does nothing else, with a load below half its number of cores and the pointer outside the window. Hosted runners hold the comparison with the base and twice the target; the 60 frames a second also there, where the base shows them | pending | passed 2026-12-27 with the limit of ADR 0035, on the code of `412645da`, Apple M2 on mains power, load 2.0 to 3.1 of 8 cores, with other programs open: scrolling 5, 0 and 1 of 3 334 frames over 4 ms in three runs, the slowest 7.13, 3.80 and 4.69 ms; keys p50 0.620 ms, p99 6.763 ms; echo p99 0.269 ms beside a flood, 60.0 frames a second; start cold 178 ms at most of 250, warm 108 ms at most of 120. Run R1 (R1-9) had failed by scrolling, with the limit of then: 3, 1 and 5 frames over 4 ms | pending |
| MV-GATE-3 | `AC-TERM-03`: one hour of `cargo +nightly fuzz run <target> -- -max_total_time=3600 -timeout=10 -rss_limit_mb=2048` for each target of `nightly.yml`, whose own runs are 10 minutes. `docs/08` §5 wants the line on the three systems | passed 2026-12-27: an hour of each of the six targets on `4e11ce79`, on a hosted runner | passed, run R3: an hour of each of the six targets on `44156ed1`, no crash, hang or memory over the limit | passed 2026-12-27: an hour of each of the six targets on `4e11ce79`, on a hosted runner |
| MV-GATE-4 | `vttest`, the menus 1, 2, 3, 6, 8 and 11 of `docs/08` §6; the result goes to the release notes | pending | partial, run R1: vttest 2.7 at 80×24, the menus typed by a script and their screens read: 1, 2, 3, 6, 8 and 11 are right, except what `docs/user/compat.md` lists (132 columns, protected fields, DA3) and what it leaves out (R1-4). Not run: SRM, S8C1T, SL and SR. By eye pending. Run R2: `compat.md` now lists those of R1-4 | pending |
| MV-GATE-5 | The application list of `docs/08` §6: each one started, used for 2 minutes, resized, scrolled and closed | pending | partial, run R1: `vim`, `nvim`, `emacs -nw`, `nano` (pico here), `tmux`, `less`, `htop`, `btop`, `fzf`, `lazygit`, `mc`, `ncdu`, `cmatrix`, `man`, `git log --graph --color`, `bat` and `rg`: started, used by keys, resized twice and closed, and the shell was back each time. Seconds, not 2 minutes. `ssh`, `claude` and `codex` pending | pending |
| MV-GATE-6 | `AC-MEM-02` where ADR 0031 was not measured: `cargo xtask memcheck --idle` on macOS 12 and on an Intel Mac, with the window in view until it ends; the `MEMCHECK` line has the window below 22 000 000 bytes | not needed | pending | not needed |
| MV-GATE-7 | ADR 0031 in the package: install the `.dmg` of `cargo xtask dist`, open Ferrum from Finder, leave one empty session for 10 s; `footprint -p $(pgrep -x ferrum)` has *Malloc Small* with a reclaimable part of some MB, `ps -o args= -p $(pgrep -x ferrum)` has no `--heap-tried`, and `env` in the session has no `MallocSpaceEfficient` | not needed | passed, run R1: the app of the `.dmg` in another folder, started with `open`: *Malloc Small* 4 992 KB, 4 288 KB of them reclaimable, no `--heap-tried`, and no `MallocSpaceEfficient` in the session | not needed |
| MV-GATE-8 | `docs/03` §4, informational: `cargo xtask alacritty`, which builds Alacritty 0.17.0 from source in the system's temporary folder and shows ten windows for a few seconds each. The ratio goes to the release notes; the goal is 1.5 at most. It needs `cat`, so not on Windows | pending | passed, run R1: medians 1.13 s and 1.11 s, ratio 1.02 | not possible yet |

## Later work packages

Rows for IME, compositor behavior and signing are added with the later work packages
(`docs/spec/docs/12-build-order.md`); HiDPI rows are in the renderer section.
