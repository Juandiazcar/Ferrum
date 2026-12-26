# ferrum-platform

**Responsibility:** clipboard, directories, single-instance, own-process memory metric and daemon autostart behind traits.

**Status:** partial. Contents so far:

- `private_fs::{create_private_dir, create_private_file}` (WP-04): owner-only creation (0700 and
  0600 on Unix; on Windows an access list for the user and `SYSTEM` only on the directory, passed to
  what is created inside, and on the file itself, whatever directory it is in), passed by the composition roots to
  `ferrum_config::archive::StagingFs` for imports (`docs/10` §4).
- `Dirs` (WP-06): the config, data, state and run directories (`FERRUM_*_DIR` overrides, the
  `ferrum-portable` marker, then XDG / `Library` / `AppData`; `docs/11` §1) and
  `prepare_private_dir`, which creates the run directory owner-only and refuses one another user
  owns or can enter (`docs/10` §2; on Windows: owned by the user, an access list naming only the
  user and `SYSTEM`; Linux falls back to `/tmp/ferrum-<uid>`).
- `instance` (WP-06): the single-instance lock (an OS file lock, released by the OS even after
  `kill -9`) and the 32-byte handshake nonce file, mode 0600.
- `ipc` (WP-06): the daemon endpoint behind the `Listener` and `Connection` traits (`mio`
  sources, maintainer decision Q-32): a Unix socket, mode 0600, or the named pipe
  `\\.\pipe\ferrum-<SID-hash>` with an owner-and-`SYSTEM` DACL, first instance, remote clients
  rejected. `Connection::is_peer_owner` checks the peer the same way on every OS once its first
  bytes arrived (`SO_PEERCRED`, `getpeereid`, the pipe client token by impersonation).
  `connect` is the blocking client of the tests and tools (the UI uses `interprocess`, Q-32); it
  checks that the pipe server runs as the user and is overlapped on Windows, so one thread can
  read while another writes.
- `memory` (WP-06): `MemoryRelease`, freed heap memory back to the OS (`docs/03` §3 rule 7):
  `malloc_trim(0)` on glibc, `mi_collect(true)` for `mimalloc` on macOS, `HeapCompact` on Windows.
  `use_compact_system_heap` (macOS, ADR 0031): the process starts over once, at the start of `main`,
  so that the system's own allocator offers the pages that `AppKit` frees to the system.
  `map_large_blocks_apart` (glibc, ADR 0016): `free` alone gives back a block of 32 KiB or more.
- `ipc::endpoint` and `ipc::server_pid` (WP-08): the address the UI's `interprocess` client
  connects to (the socket path, or the pipe name), and the process id of the daemon serving a
  connection after checking it runs as the current user (`SO_PEERCRED`, `LOCAL_PEERPID`,
  `GetNamedPipeServerProcessId` plus the server's token), for the live memory of the status bar.
- `ipc::Waker` and `ipc::read_or_wake` (WP-08): the UI's IPC thread reads its connection or is
  woken from another thread (requests, writes to send, shutdown) without a timer: `poll` on the
  socket and a socket pair on Unix (rustix); an overlapped `ReadFile` and an event with
  `WaitForMultipleObjects`, the read cancelled by `CancelIoEx`, on Windows. The same wait ends for
  the sources and the deadline of `ipc::Until` (the folder picker's helper, the clipboard), after
  the connection's bytes; `ipc::wait` is it without a connection.
- `memory::process_memory` (WP-08): a process's memory with the metric of `docs/03` §1 (PSS of
  `/proc/<pid>/smaps_rollup`, `proc_pid_rusage` `ri_phys_footprint`, the private working set of
  `K32GetProcessMemoryInfo`, or on Windows builds before 20348 that do not fill it, PDH's
  `\Process(*)\Working Set - Private` of the instance whose `ID Process` is the pid), for the
  status bar (`FR-UI-005`, `docs/11`).
- `autostart::spawn_daemon` (WP-08): starts `ferrumd` detached (Unix: `setsid` in the child;
  Windows: `DETACHED_PROCESS` in a new process group), `FR-SESS-003`, `docs/11` §2; and
  `autostart::terminate_daemon`, which stops a daemon that refused the UI's protocol version
  when the user restarts it (`docs/02` §4): `SIGTERM`, or `TerminateProcess`.
- `installed_shells` (WP-13, `FR-SESS-004`): the shells the settings offer as profiles, at most
  `MAX_SHELLS` (32: a computer has a handful, and `/etc/shells` is not ours to trust with the
  size): the login shell, `/etc/shells`, `bash`, `zsh`, `fish` and `pwsh` on the `PATH`; on Windows
  PowerShell 7, Windows PowerShell, `cmd`, Git Bash and the WSL distributions (`wsl -l -q`, given
  2 s).
- `bell::ring` (WP-13, `FR-TERM-018`): the system's alert sound (`NSBeep`, `MessageBeep`, `XBell`); it
  says when there is none, as on Wayland. `open_path` opens a file or folder with the system's
  program for it.
- `window_manager::ask` (WP-16, `FR-UI-012`): whether the X11 window manager is a tiling one or cannot move
  a window that asks (`_NET_WM_MOVERESIZE`), so that the native titlebar is used. The server is asked on a
  thread and has 500 ms; without an answer the native titlebar is used
  (`docs/11` §4.1). `can_ask` is `false` elsewhere.
- `restoration::turn_off` (macOS): `AppKit` does not save the windows for its own restoration, which held the
  main thread for up to 24 ms 30 s after the start. Ferrum restores no windows; the size and place it keeps are
  its own (`window.toml`). The setting, `ApplePersistence`, is not documented by Apple: where it has no effect
  such a frame is late, and nothing else changes.
- `secure_input::SecureInput` (macOS, WP-16, `docs/11` §3): keeps the keystrokes from other apps while it is
  held; let go when dropped, and by the system when the process ends. The two calls are behind
  `SecureEventInput`, as their effect is shared by every process.
- `default_shell` (WP-06): the shell used without a profile (`docs/11` §1, §4): `$SHELL`, the user
  database entry (`getpwuid_r`), the first installed shell of `/etc/shells`; on Windows `pwsh`,
  then Windows PowerShell, then `%COMSPEC%`.
- `present`: the window presenter (`docs/02` §6) behind the `WindowPresenter` trait;
  `window_presenter` makes the platform's one. Linux and Windows: `softbuffer`'s buffers,
  presented with their damage; on X11 the `softbuffer` context is made again every 8 192 frames,
  because it keeps 8 bytes of every frame it presents (`softbuffer` 0.4.8, `AC-MEM-05`). macOS
  (`docs/11` §3, ADR 0029): `LayerPresenter` adds an opaque
  `CALayer` to the window's view and shows an `IOSurface` (`BGRA`, rows of exactly the frame's
  width, tagged with the device RGB color space) as its contents; the renderer paints straight
  into the surface, locked for the CPU. A surface the compositor still reads
  (`IOSurfaceIsInUse`) is never painted: a frame takes a free surface other than the shown one,
  a new one when there is none, up to three (`docs/03` §2), else `present` answers `Busy` and the
  caller asks for the frame again one `refresh_interval` later (the screen's
  `maximumFramesPerSecond`). Each frame reports its buffer age (frames since that surface was
  shown; 0 when new, resized, or discarded by the system). The surfaces not shown are marked
  purgeable (`IOSurfaceSetPurgeable` volatile), so a window at rest counts one frame of pixels,
  except one the compositor still reads: `release_spares` tells the caller to ask again one
  `refresh_interval` later. The alpha byte of the damage is set opaque at present. Main thread
  only (`PresentError::NotMainThread`).
- `clipboard` (WP-11): the `Clipboard` trait and `SystemClipboard`, opened on first use: text both
  ways, a clipboard image read, the primary selection on Linux only (`docs/11` §5). macOS and
  Windows: `arboard`, every call answers at once. Linux (`docs/14` Q-50): a connection of its own
  that the caller waits for (`watch`, `deadline`) and serves (`advance`), with no thread and no
  polling; the UI's IPC thread does. `x11` has the owner's and the reader's state machines (ICCCM:
  `TARGETS`, `TIMESTAMP`, `MULTIPLE`, `INCR` both ways) over a `Server` trait and the `x11rb`
  connection behind it; `wayland` has the offers and the pipes' transfers and the connection
  (`ext-data-control-v1`, else `wlr-data-control-unstable-v1`); without either protocol the X
  server of `DISPLAY` (XWayland) is used. A read is pending by its token and ends within 5 s; reads
  hold 64 MiB together at most, 8 reads and 16 transfers to other programs at once. A read says
  `Empty` only when the content asked for is not there; any other error is `Failed`, which the UI
  shows. `tests/clipboard.rs` copies and pastes between two real connections (`DISPLAY` or
  `WAYLAND_DISPLAY`; skipped without).
- `end_signal`: `SIGTERM`, `SIGINT` and `SIGHUP` as a descriptor the daemon's loop waits for, so it
  wipes the clips and spill files before it ends (`docs/10` §4). Nothing on Windows.
- `clips` (WP-11): a pasted image saved as `<clips dir>/<milliseconds>.png`, owner-only
  (`docs/10` §4) and marked as Ferrum's (a PNG text chunk right after the header; `save_png` puts
  it into the PNG another program gave without decoding it, its chunks and its size checked), at
  most 64 MP, and
  `remove_old`, which removes the clips older than 24 h (`docs/09` §5): only regular files named
  like a clip that carry the mark, so the user's own files in a directory they chose are safe. One
  dated in the future (the clock was set back) is dated now, and one that could not be removed is
  tried again after an hour. The daemon sweeps them while it runs and removes them all when it
  exits.
- `wake_timer` (WP-11): `WakeTimer`, one wake-up of an event loop at a wall-clock time, also when
  the computer slept past it: `timerfd` on `CLOCK_BOOTTIME`, a `kqueue` timer with
  `NOTE_MACH_CONTINUOUS_TIME`, a waitable timer at an absolute time (Windows). No thread.
- `launch::become_program` and `private_fs::share` (WP-18): how `ferrum` and `ferrum-update` hand over to each
  other, and the permissions of the files an update installs.
- `launch` (WP-11): `Launcher` opens URLs with the platform's opener (`open`, `xdg-open`,
  `url.dll`) and runs the editor command template, both as argv arrays (`docs/10` §3 item 7),
  at most 16 processes not yet reaped; `host_name` for `file://` links.
- `pointer::pointer_in_window` (WP-11): `XQueryPointer` on the window's Xlib connection at a
  drop on X11 (`docs/14` Q-46 option A, `x11-dl`).

| | |
|---|---|
| Allowed internal dependencies | none (leaf service) |
| Must never depend on | any other ferrum crate; pure crates never import it |
| `unsafe` | allowed only in audited modules (`#![deny(unsafe_code)]` + local `#[allow]`): `src/win32.rs`, `src/ipc/windows/sys.rs`, `src/ipc/windows/client.rs`, `getpeereid` and `LOCAL_PEERPID` in `src/ipc/unix.rs`, `src/shells/passwd.rs`, `src/memory.rs`, the `setsid` and `TerminateProcess` of `src/autostart.rs`, the `kevent` (macOS) and waitable timer (Windows) of `src/wake_timer.rs`, `src/pointer.rs`, `src/bell.rs`, `src/restoration.rs` and `src/secure_input.rs` (macOS), and `src/present/layer.rs` and `src/present/surface.rs` (macOS), each block with `// SAFETY:` |

The authoritative edge table is `docs/spec/docs/04-repository-structure.md` §2, enforced by
`cargo xtask check-deps` from `xtask/deps-rules.toml`.
