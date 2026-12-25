# ferrum-app

**Responsibility:** composition root of the `ferrum` binary: `winit` glue, event loop and wiring
of all crates (`docs/02` §1).

**Status:** WP-08 walking skeleton (one window with the custom titlebar, the sidebar, one
terminal pane and the status bar with Ferrum's live memory) and WP-09 projects: the sidebar's
actions, dialogs and quick switch sent to the daemon, the empty state, dropped folders and the
folder-picker helper. WP-14: exports and imports in a helper process. WP-13: settings applied and
stored while running. Several windows (`FR-UI-018`).

| | |
|---|---|
| Allowed internal dependencies | ferrum-vt, ferrum-scrollback, ferrum-proto, ferrum-pty, ferrum-daemon, ferrum-render, ferrum-ui, ferrum-config, ferrum-project, ferrum-platform |
| Used | ferrum-ui, ferrum-render, ferrum-proto, ferrum-config, ferrum-project, ferrum-platform, ferrum-daemon (its rotating log file only) |
| External dependencies | `winit`, `interprocess` (the UI's IPC client, Q-32), `rfd` (the folder-picker helper only, ADR 0025), `muda` (the menu bar, macOS), `lexopt`, `anyhow`, `tracing`, `tracing-subscriber`, `mimalloc` (macOS, ADR 0016); in `ferrum-update` only: `ureq`, `rustls`, `minisign-verify`, `sha2`, `tar`, `flate2` |
| Must never depend on | ferrum-testkit (except as a dev-dependency) |
| `unsafe` | forbidden (`#![forbid(unsafe_code)]`) |

Binaries: `ferrum` (`src/main.rs`) and `ferrum-update` (`src/updater/main.rs`, ADR 0030), which share the library
`src/update.rs`: how an update is found, checked, staged and put in place. Options `--native-titlebar` and, for the
helpers the UI starts, `--pick-folder`, `--pick-archive`, `--pick-theme`, `--pick-shortcuts`, `--transfer` and `--list-installed`, each with a `<token>`; `--version`; `--updated` and `--not-updated` from `ferrum-update`; the `FERRUM_*_DIR`
variables move the per-user directories (`docs/11` §1).

## Model

- **Threads** (`docs/02` §5, `docs/05` §5): the main thread runs the event loop, input and
  painting, and queues frames to the daemon (bounded). The `ipc` thread connects (starting
  `ferrumd` from next to `ferrum` on demand, retrying with backoff that grows until a `Welcome`,
  `docs/02` §10), makes the blocking reads, decodes frames and forwards them through the
  `EventLoopProxy`. Every blocking call is made there: the main thread wakes the read
  (`ferrum_platform::ipc::read_or_wake`) to have the frames written, `.git/HEAD` read (on
  session focus, cwd change and window focus), the system fonts scanned or a test script's
  files written, and (WP-09) what dropped, picked or typed paths name with their branches, and
  the folder-picker helper started and reaped; the memory of both processes is sampled at most every 2 s while the window is
  visible, only when the thread is awake anyway, so an idle app has no timer (`NFR-PERF-06`). A
  daemon refusing this UI's protocol version (`docs/02` §4) is shown in the status bar, which
  offers its restart; a refused nonce is retried with backoff. Dropping the app wakes and joins
  the thread.
- **Startup**: settings, keybindings and the window state (`window.toml`) are read before the
  event loop runs; the window opens at the saved size (first run: 1440×900 logical pixels) and
  place, fitted inside the display holding the saved place (else the primary display); after the daemon's state
  (`Synced`) the window shows the first project and its first session, opening the project when
  it has none (`OpenProject`: its startup recipe, or one session); with no project it shows the
  empty state (`docs/09` §2), whose *Quick terminal* starts a session in the synthetic Scratch
  project. The session is attached at the pane's grid size. The window state (size, place, sidebar width) is written as the loop ends, also when the system ends the app.
- **One `Glyphs` per process** (`docs/03` §2: one glyph cache), shared by every window. The
  embedded font only at start; the system fonts are scanned lazily, on the `ipc` thread, when a
  character needs them or another family is configured. LCD text follows `appearance.lcd_text`
  (the renderer applies it over opaque backgrounds only, `docs/02` §6).
- **Window** (`window.rs`): decorations off (Linux, Windows) or the transparent titlebar with
  the native traffic lights (macOS, `docs/11` §4.1), or the native titlebar
  (`--native-titlebar`, `window.titlebar = native`); `winit` events become `ferrum-ui` events and
  window actions (drag, resize, minimize, maximize, window menu, cursor, fullscreen) act on the
  window; IME is on and its candidate window follows the cursor.
- **Several windows** (`app/windows.rs`, `FR-UI-018`): windows of this one process, which share the
  connection, the threads, the glyph cache, the state and the settings. The fields of `App` hold the
  window *in hand* (the one with the keyboard between events); the others are `Parked` and trade
  places with it for what concerns them: `in_window_of` (a frame, a bell, a program's clipboard
  request), `each_window` (the state, the settings, an answer, matched by its id) and `with_parked`. No
  project is in two windows, so each session has one size and one pane; `go_to` shows a project where
  it is, else where `window.open_project_in` says. Only the last window asks about the sessions.
  On X11 with a tiling window manager the native titlebar is used by itself (`app/desktop.rs`): the server is
  asked on a thread, and the first window opens with the answer.
- **Keys** (`keys.rs`): the key without modifiers, the text, the base-layout key (kitty), and
  the per-OS rules of `docs/11`: macOS Option-as-Alt (§3, `window/option.rs`: `winit` is told too, or
  the system would compose accents), Windows AltGr (§4).
- **Menu bar** (`menu.rs`, `app/menus.rs`, macOS): About, Settings, Secure Keyboard Entry, Hide, Quit,
  Copy, Paste, Select All and Minimize, with the shortcuts in force. After each turn of the loop its look
  follows the window (`Look::of`): an item with nothing to act on is disabled. The system takes an item's
  keys before a window sees them, so no item has keys while every key is for the window (pass-through, a
  shortcut being chosen).
- **Quit** (`app/closing.rs`): every window closes and `window.keep_sessions_on_close` is asked or followed
  once. When the system ends the app, the state is saved first, then sessions that shall
  not be kept are told to end; the wait for a daemon that does not read is 2 s
  (`Ipc::stop`, which also tells of a write that failed).
- **Windows** (`build.rs`): `packaging/windows/ferrum.manifest` is embedded (Per-Monitor-v2 DPI, long paths),
  and the program is of the window subsystem.
- **Presenting** (`paint.rs`): the window's buffer, through `ferrum-platform`'s
  `WindowPresenter` (`softbuffer` on Linux and Windows, the `IOSurface` presenter on macOS,
  `docs/11` §3), is painted in place with the buffer age it reports and presented with the
  damage rectangles; nothing is presented when nothing changed. The window paints no more
  frames than its display shows, one per refresh interval (`docs/02` §6, `FrameRetry::has_turn`): rows of the focused pane are
  painted when they arrive (the daemon paces them), those of another pane when the display is due a
  frame, and what brings no rows (a title, the pointer, a blink) then too, beside output with the
  next rows. An echo between two frames of another pane comes one frame early, and text typed or
  composed in the window itself never waits; the others then give up a turn. The interval is the
  presenter's (macOS), else that of the monitor the window is on, else that of 60 Hz. When the compositor still reads every buffer
  the presenter may paint, nothing is painted and the frame is asked again one display interval
  later (`paint/retry.rs`: the event loop's deadline, only while a frame waits, at most 120 times
  per frame, then at the next event: output, input, focus, the window shown again), the view
  keeping its changes. A spare buffer the compositor still reads after a frame is checked again
  the same way until it can be released (`ReleaseCheck`). The buffers are released while the window is minimized or covered (`docs/03` §5).
- **Projects** (`app/projects.rs`, `app/projects/actions.rs`, WP-09): the shown project and
  focused session, the sidebar's and the dialogs' actions as protocol messages (the 1.0 forms to
  a daemon older than protocol 1.3), the session a request's `Answered` names shown (nothing
  else takes the window), a project opened only on an explicit show or at a first startup,
  next/previous project, the sidebar chips' branches, and the folder picker's answer handed to
  the dialog that asked.
- **Layouts** (`app/panes.rs`, `state/layouts.rs`, WP-10): each project's split tree from the
  daemon's state and `LayoutEvent`s (read with `ferrum_daemon::layout`, checked against the
  project's sessions); the window's pane actions as protocol 1.0 messages (`SaveLayout`; a
  split's `CreateSession`, then the new session beside the pane; a dropped session placed beside
  or in place of a pane, moved in with `MoveSession` first when it is another project's; the
  quick switch's *open in split*, in any project); a focused session the layout does not show
  takes the focused pane's place. A save shows at once and stays in flight until the daemon
  answers it: the echo of an older save is skipped while a newer one is in flight, and an answer
  matching no save (a refusal, another client) is the daemon's layout and wins. With
  `projects.restore_last_layout` off a project opens on one pane in this launch, its stored
  layout untouched until the window edits it (a reconnect changes nothing). The refused-split
  shake's `Action::Animate`, dispatched by `App::dispatch` (what `run_actions` calls), arms one
  wake-up a step (`pending.animation_at`); `step_animation` (what `new_events` calls) consumes it
  and steps the window; a disconnect keeps the armed step, so the shake ends.
- **Lost connection** (`app/handler.rs`, `docs/09` §12): the windows keep what they show, frozen, until
  a daemon has told its whole state again (`Synced`); then the panes are attached again. Until then no
  message about a session goes out, as another daemon may give its number to another one.
- **Files set aside** (`app/set_aside.rs`, `docs/09` §12): the settings, the shortcuts, the
  window's state and the project files that could not be used are named, with their backups, in a card
  of every window until *Open backup folder* or *Dismiss*.
- **Settings** (`app/settings.rs`, `ipc/settings.rs`, WP-13): a change is in force at once, the IPC
  thread writes the file, and then the daemon is told to read it again (`ReloadSettings`, protocol
  1.7; an older daemon keeps its settings until it starts again). The answer has what the
  file holds, which is what stays in force. The same thread lists themes and imports themes and
  shortcuts; the fonts and shells are found by a helper process (`installed.rs`). `app/recent.rs`
  keeps the projects shown last. `app/bell.rs` rings at most once in 240 ms;
  `app/closing.rs` keeps or ends the sessions when the last window closes.
- **Folder picker** (`pick.rs`, `ipc/chores.rs`, ADR 0025 decision 3, `docs/14` Q-06): `ferrum
  --pick-folder <token>` opens the native dialog (`rfd`), prints the chosen folders (each path as
  the OS holds it, then a zero unit) and exits; the IPC thread starts it, one at a time, and
  waits on its output pipe (Unix) or process handle (Windows) in the same wait as its read of
  the daemon. The dialog's libraries never load in the UI process; the dialogs' path field is
  the fallback when the helper cannot answer. `--pick-archive <token>` chooses one `.ferrum` file.
- **Export and import** (WP-14, `transfer.rs`, `app/transfer.rs`, `FR-DATA-002`/`003`): `ferrum
  --transfer <token>` reads one job from its standard input, does it and prints the outcome (both
  TOML), started and awaited as the pickers are, so packing never holds the window, the IPC
  thread or the daemon. It reads and replaces the settings, keybindings and themes itself; the
  projects and histories are the daemon's, asked for over its own connection (protocol 1.5) and
  handed over in `data_dir/.transfer-<id>`. An import swaps its own files (`ferrum_config::swap`),
  has the daemon swap the projects, then commits or undoes the first swap. One that was cut short
  is ended the way the daemon's part ended (`transfer/recovery.rs`): by the helper itself when the
  daemon goes away (the IPC thread ends pickers and exports with the connection, never an import),
  else before the settings are read at start and before another import. With the lock the daemon
  holds while it imports, and once the staging directory is gone, that part cannot change any more.
  The outcome says whether the import is undone, or not yet, and whether something the user changed
  meanwhile was kept apart. Windows and helpers share `data_dir/.transfer.lock`; the one that
  starts alone removes every staging directory and the half-written archives they note, any other
  only those over a day old, and none while an import could not be ended. No lock is waited for
  without a bound. `transfer/concerns.rs`
  lists what an archive brings that can run something or loosen a protection, each value on one
  line with its hidden characters escaped and, when it is cut, the count of what is missing. The job and outcome never go to argv or the log. One transfer runs at a time; leaving the dialog stops any but an import.
- **Selection, clipboard, drops and links** (`app/clipboard.rs`, `app/clipboard/links.rs`,
  `ipc/desk.rs`, WP-11): `SelectStable` goes to the daemon, a copy asks it for the selection's text
  (protocol 1.4; none against a 1.3 daemon) and the IPC thread writes it to the clipboard or the
  primary selection (`ferrum_platform::clipboard`, never on the main thread). On Linux the same
  thread then gives the text to the programs that paste it, in the wait it already blocks in,
  connected to the daemon or not, and a read is pending until the clipboard's owner answered, at
  most 5 s, while frames and keys go on (`docs/14` Q-50); a paste reads the clipboard there and hands the text, or a pasted image saved as
  a clip and its quoted path (`FR-UI-011`), to the window's paste policy; the paths of one drop
  (collected over the turn of the event loop) are quoted for the session's shell (its profile's
  program, else the default profile's, else the login shell) and pasted (`FR-UI-010`); a path
  that is not valid text is refused with a notice, never pasted changed (`docs/11` §4); on X11 the
  drop's place is asked of the X server (`docs/14` Q-46). OSC 52 requests go to the window's
  policy and an allowed read is always answered (`ClipboardReply` with the read's number: empty
  when there is nothing, or more than the 750 000 bytes an answer carries). A URL opens only when
  its scheme is in `terminal.url_schemes` (a `file:` URL only for a file of this machine: no other host, no path
  Windows reads as `//server`), a `path:line[:col]` (`~` is the home directory) with the editor
  command template run as an argv array (`docs/10` §3 items 6 and 7); what does not open says why
  in the status bar. The text inputs copy and paste through the same chores. At most 64 chores
  wait for the IPC thread.
- **Search, prompts and the working directory** (`app/search.rs`, WP-12): `Find` and
  `ListPrompts` go to the daemon and their answers to the window; the focused session's directory
  is asked for again when it or the window gets the focus (`RefreshCwd`, protocol 1.5).
- **Timers** (deadlines of the event loop): the cursor blink, armed while a blinking cursor shows
  in a focused window; the sidebar tooltip's one-shot delay, armed when the pointer comes to rest
  on a session item; a frame waiting for a free buffer (above), only while one waits; the check
  of a spare buffer still read, only while one is kept; a selection drag's auto-scroll step, only
  while the drag is past a pane's edge; an open search's refresh and the reading of a shown
  scrollbar's marks, only after new output, and the scrollbar's end, only while it shows. The
  daemon, not the app, removes the old clips.
- **State** (`state.rs`): projects and sessions from the daemon's events, the sidebar model and
  `docs/09` §2 name resolution (user name, program title when `terminal.use_program_title`,
  profile name and directory).
- **Test script** (`script.rs`, `FERRUM_TEST_SCRIPT`): steps that drive the real app for the
  system tests and measurements (wait for text, type, keys, snapshots as BMP, keystroke latency
  to frame-ready, the startup memory report, resize, several windows, quit, a quick terminal). Unset, nothing of it
runs.
- **Log**: `ferrum.log` in the state directory, `warn`, 1 MB × 3, no content or paths.

## Tests

Unit tests:

- `state`, `script`, and `ipc` (the chores: path checks, helpers started on the IPC thread);
- `app/projects`: drafts and the 1.0 forms; `tests/windows.rs`: several windows; `tests/transfer.rs`: one transfer at a time;
  `tests/panes.rs`: splits, drops, open in split, stale echoes and refusals,
  `restore_last_layout` across a reconnect and the shake's wake-ups, each through a fake daemon
  on protocol 1.0 and on 1.3;
- `transfer`: `AC-DATA-01` between two temporary homes, each with a real daemon;
  `tests/refused.rs`: everything that must change nothing; `tests/crashes.rs`: an import stopped at
  every step, then the window, the daemon and a second import in every order.

`tests/transfer_helper.rs` runs the real helper process. The system tests run this binary (release, driven by its test
script) with a real `ferrumd`, from `ferrum-daemon/tests/`: `latency.rs` (`cargo xtask latency`,
`NFR-PERF-01`: keystroke to frame-ready with a fake PTY echo), `memcheck_ui.rs`
(`cargo xtask memcheck`, `AC-MEM-01`, and the process base of `docs/03` §2), `ui_windows.rs` (the
same command: two windows, and what the second one adds), `startup.rs` (`cargo xtask startup`,
`AC-PERF-05`), `idle.rs` (`cargo xtask idle`, `AC-PERF-06`), `flood.rs` (`cargo xtask flood`,
`AC-PERF-04`: the frames a second of the window that shows the flood), `scroll.rs`
(`cargo xtask scroll`, `docs/03` §4), `cat.rs` (`cargo xtask alacritty`) and `soak.rs`
(`cargo xtask soak`, `AC-MEM-05`). Window behavior a display shows is in
`docs/manual-verification.md` (MV-08-*).

The authoritative edge table is `docs/spec/docs/04-repository-structure.md` §2, enforced by
`cargo xtask check-deps` from `xtask/deps-rules.toml`.
