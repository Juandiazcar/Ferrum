# ferrum-platform

**Responsibility:** clipboard, directories, single-instance, own-process memory metric and daemon autostart behind traits.

**Status:** partial. Contents so far:

- `private_fs::{create_private_dir, create_private_file}` (WP-04): owner-only creation (0700 and
  0600 on Unix; on Windows an access list for the user and `SYSTEM` only, inherited by the files
  inside), passed by the composition roots to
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
- `ipc::endpoint` and `ipc::server_pid` (WP-08): the address the UI's `interprocess` client
  connects to (the socket path, or the pipe name), and the process id of the daemon serving a
  connection after checking it runs as the current user (`SO_PEERCRED`, `LOCAL_PEERPID`,
  `GetNamedPipeServerProcessId` plus the server's token), for the live memory of the status bar.
- `ipc::Waker` and `ipc::read_or_wake` (WP-08): the UI's IPC thread reads its connection or is
  woken from another thread (requests, writes to send, shutdown) without a timer: `poll` on the
  socket and a socket pair on Unix (rustix); an overlapped `ReadFile` and an event with
  `WaitForMultipleObjects`, the read cancelled by `CancelIoEx`, on Windows.
- `memory::process_memory` (WP-08): a process's memory with the metric of `docs/03` §1 (PSS of
  `/proc/<pid>/smaps_rollup`, `proc_pid_rusage` `ri_phys_footprint`, the private working set of
  `K32GetProcessMemoryInfo`, or on Windows builds before 20348 that do not fill it, PDH's
  `\Process(*)\Working Set - Private` of the instance whose `ID Process` is the pid), for the
  status bar (`FR-UI-005`, `docs/11`).
- `autostart::spawn_daemon` (WP-08): starts `ferrumd` detached (Unix: `setsid` in the child;
  Windows: `DETACHED_PROCESS` in a new process group), `FR-SESS-003`, `docs/11` §2; and
  `autostart::terminate_daemon`, which stops a daemon that refused the UI's protocol version
  when the user restarts it (`docs/02` §4): `SIGTERM`, or `TerminateProcess`.
- `default_shell` (WP-06): the shell used without a profile (`docs/11` §1, §4): `$SHELL`, the user
  database entry (`getpwuid_r`), the first installed shell of `/etc/shells`; on Windows `pwsh`,
  then Windows PowerShell, then `%COMSPEC%`.
- `present`: the window presenter (`docs/02` §6) behind the `WindowPresenter` trait;
  `window_presenter` makes the platform's one. Linux and Windows: `softbuffer`'s buffers,
  presented with their damage. macOS (`docs/11` §3, ADR 0029): `LayerPresenter` adds an opaque
  `CALayer` to the window's view and shows an `IOSurface` (`BGRA`, rows of exactly the frame's
  width, tagged with the device RGB color space) as its contents; the renderer paints straight
  into the surface, locked for the CPU. A surface the compositor still reads
  (`IOSurfaceIsInUse`) is never painted: a frame takes a free surface other than the shown one,
  a new one when there is none, up to three (`docs/03` §2), else `present` answers `Busy` and the
  caller asks for the frame again one `refresh_interval` later (the screen's
  `maximumFramesPerSecond`). Each frame reports its buffer age (frames since that surface was
  shown; 0 when new, resized, or discarded by the system). The surfaces not shown are marked
  purgeable (`IOSurfaceSetPurgeable` volatile), so a window at rest counts one frame of pixels; the alpha byte of the damage is set opaque at present. Main thread only
  (`PresentError::NotMainThread`).
- `clipboard` (WP-11): the `Clipboard` trait and `SystemClipboard` (`arboard`, opened on first
  use): text both ways, a clipboard image read as RGBA, the primary selection on Linux only
  (`docs/11` §5); every call may block, so the UI calls it on its IPC thread. On X11 `arboard`
  serves the selections on a thread of its own (`docs/14` Q-50).
- `clips` (WP-11): a pasted image saved as `<clips dir>/<milliseconds>.png`, owner-only
  (`docs/10` §4), and `remove_old`, which removes the clips older than 24 h (`docs/09` §5) and
  only files named like a clip; the daemon removes them all when it exits.
- `launch` (WP-11): `Launcher` opens URLs with the platform's opener (`open`, `xdg-open`,
  `url.dll`) and runs the editor command template, both as argv arrays (`docs/10` §3 item 7),
  at most 16 processes not yet reaped; `host_name` for `file://` links.
- `pointer::pointer_in_window` (WP-11): `XQueryPointer` on the window's Xlib connection at a
  drop on X11 (`docs/14` Q-46 option A, `x11-dl`).

| | |
|---|---|
| Allowed internal dependencies | none (leaf service) |
| Must never depend on | any other ferrum crate; pure crates never import it |
| `unsafe` | allowed only in audited modules (`#![deny(unsafe_code)]` + local `#[allow]`): `src/win32.rs`, `src/ipc/windows/sys.rs`, `src/ipc/windows/client.rs`, `getpeereid` and `LOCAL_PEERPID` in `src/ipc/unix.rs`, `src/shells/passwd.rs`, `src/memory.rs`, the `setsid` and `TerminateProcess` of `src/autostart.rs`, and `src/present/layer.rs` and `src/present/surface.rs` (macOS), each block with `// SAFETY:` |

The authoritative edge table is `docs/spec/docs/04-repository-structure.md` §2, enforced by
`cargo xtask check-deps` from `xtask/deps-rules.toml`.
