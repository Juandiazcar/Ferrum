# ferrum-daemon

**Responsibility:** session manager, event loop, client server and layout persistence (library behind the ferrumd binary).

**Status:** WP-06. Binary: `ferrumd` (`src/main.rs`); the library holds all logic.

On Windows `build.rs` embeds `packaging/windows/ferrum.manifest` in `ferrumd.exe` (long paths, `docs/11` §4).

## Model

`Daemon` owns every session, project and client on one I/O thread polled with `mio`
(`docs/02` §5); one `daemon-worker` thread takes the heavy work. Platform behavior is injected
through `Ports` as traits (ADR 0023): the `PtyBackend` and `ExitWatch` of `ferrum-pty`, the IPC
`Listener` and `MemoryRelease` of `ferrum-platform`, a `SpillFactory`, a `ClipSweep`
(removing old pasted images) and a `Clock`. Only `src/main.rs` names the real implementations (spill files in the run directory included).
`echo_pty::EchoBackend` is the fake PTY echo of the latency measurement (`docs/03` §4): every
byte written comes back as output in the daemon's process, no terminal and no child; `ferrumd`
uses it only when `FERRUM_TEST_ECHO_PTY` is set at startup, which only `tests/latency.rs` does.

| Module | What it does |
|---|---|
| `server` | the loop: accept clients, check the peer's user after its first bytes, the handshake within 5 s, per-client mutation rate limit, PTY output read in 64 KiB chunks into one shared buffer with a fairness quantum of 64 KiB and at most 8 reads per session per turn, input written without blocking when the PTY has room, damage frames, a bounded worker backlog (writes of a file coalesce), freed memory returned to the OS when idle (at most every 30 s), idle exit (FR-SESS-003), the sweep of the pasted images when the oldest is a day old by the wall clock, sleep included, when a client connects, and a day after a connected client could have saved one (`server/clips.rs`; no other wake-up) |
| `client` | one client: its connection, framing and slow-client limits; `client/outputs.rs` holds what is queued for all clients, never more than 2 MiB together (`docs/03` §2): copies and OSC 52 requests go out whole once the client's outbox drained, are refused when they do not fit, and give their room to ordinary messages (a copy is then answered empty and truncated); only then is the client with the most unread output disconnected |
| `session` | one session: its `ferrum_vt::Terminal`, PTY parts, a bounded input buffer written on the loop (`docs/11` §5), status (`Failed` with its error after an isolated panic), `catch_unwind` around every use of its terminal state (`docs/02` §10) |
| `server/waiting`, `server/ending` | what a client changes too fast, or while an import runs, waits for its turn, bounded, also when the client is gone; closing a session never waits. `EndSessions` (protocol 1.9) ends every session and is answered once nothing its client asked for before starts another one; an import starts none until a client comes |
| `server/isolation` | what a panic costs (`NFR-REL-01`): work about one session, a request or a result of the worker about it included, fails that session; a request about none disconnects its client, as does a connection that panics; another step of the loop runs again within a second, and a result of the worker about none is lost, as the log says. A session stays in the map while its PTY is taken apart, each step caught by itself, so its program always ends and its clients are always told |
| `worker` | LZ4 seal of full history chunks (Q-21/Q-26), reflow of a lent terminal that yields after a 16 ms budget (doubled at each resume) so the session's output is read, and stops at a chunk boundary for a newer size, search over a history snapshot while the session runs, which gives way to the other jobs each 4 ms, for about 16 ms at a time, and goes on where it was (`worker/searching.rs`), the text of a copy and the ends of a long logical line (both stop once their client is gone), closing sessions, atomic project writes; every job under `catch_unwind`, and one that panicked still answers who waits for it; bounded channels both ways, and a job that did not fit is sent when the worker says there is room, so the loop does not turn meanwhile (`NFR-PERF-06`) |
| `server/images`, `session/pictures`, `worker/decoding` | images (protocol 1.6, `FR-TERM-012`, `FR-TERM-013`): on once a client says how large its cells are (`CellSize`). A session stops reading its output at an image, the worker decodes it 4 ms at a time in turn with those of the other sessions and with every other job (at most 4 s for one), and its output goes on once it is placed. The images of all sessions, from the first byte sent to the pixels kept, stay within half of `performance.image_cache_mib`; past it the images used longest ago go. An image of which nothing comes for 5 s, or that is not whole after 60 s, is given up, by a deadline that exists only while one is being sent. The placements go out before the rows of their frame (`Images`), the pixels only when a client asks (`GetImage`), at most 64 KiB at a time and only while its output drains, so text is never behind an image |
| `bus` | the internal `EventBus` (`docs/02` §9): session events, to Phase 2 subscribers and the clients |
| `view`, `frame`, `encode` | per-client views with their own dirty rows and row hashes; `Snapshot`, `Rows` and `Damage` (with `scroll_delta`: rows a scroll brings are not resent), a soft-wrapped row marked for 1.4 clients, at most one frame per frame interval (`max_fps`) and session, leading edge, input included, a congested client gets the latest state; no allocation per frame (`tests/alloc_frame.rs`) |
| `search` | literal or regular-expression search (Unicode case folding, compiled on the worker with bounded sizes) over history and screen, soft-wrapped rows joined into logical lines matched in windows of 64 KiB that overlap by 4 KiB and keep their left context (a match longer than the overlap that crosses a window's edge can be missed or cut); an expression large for the text is matched byte by byte (`search/stepped.rs`), so a search stops within milliseconds, also inside a line, once nobody waits for it; the newest 1 024 matches are kept, and on the alternate screen only the screen is searched. Protocol 1.5's `Find` gets them by stable line (`server/find.rs`), so they stay on their text while output scrolls |
| `prompts` | the prompts `OSC 133;A` marked (`ListPrompts`, `FR-TERM-009`): a flag of the line itself, kept through scroll, seal, spill and reflow and gone with an evicted line, so marks cost no memory; read on the worker (`server/listing.rs`), one request per client at a time, cancelled once nobody waits for it |
| `cwd` | the working directory: OSC 7 first; when the shell never sent one, the system is asked (`PtyChild::foreground_cwd`, Linux) on attach, on focus (`RefreshCwd`) and when the title changes, never by polling (`docs/11` §2) |
| `selection` | each client's selection of a session (protocol 1.4, `FR-TERM-014`) in the terminal's stable line numbers: words by `terminal.word_characters`, logical lines, rectangles, extended by whole words or lines; its cells go to the client after each frame that moved them (`Selection`), its text on `CopySelection` (read on the worker from a copy source, one chunk read each; cut at 1 MB; one copy per client at a time and 64 waiting, each answered, a refused one empty and cut). A client names lines by their stable numbers (`Start`, `Extend`), counted from the number of its screen's top row (`ScreenTop`, sent before the frame it belongs to when it changed) and held to the lines there are; points of another numbering are ignored, and a resize, which renumbers the lines, or a change of screen ends the selection. A logical line of more than 1 000 rows is walked on the worker (`server/select.rs`). OSC 52 requests go to 1.4 clients (`Clipboard`; `c` names the clipboard, `p` the primary selection, both when both are named), a numbered read waits for the user's `ClipboardReply` to that number (`docs/10` §3 item 4, kept while the terminal is lent), whose answer of up to 1 MB of base64 goes to the session's input queue past the cap on query replies |
| `projects`, `layout` | the authoritative project store (`data_dir/ferrum/projects/<id>.toml`, sidebar order in `project-order.toml`), layout conversion (`layout`, public: `ferrum-app` reads and writes the wire form with it); every `SaveLayout` is answered with a `LayoutEvent` (announced when stored, sent back to its sender with the stored layout when refused or dropped by the rate limit); a mutation is echoed only after its file is written; files set aside at start, the settings among them, are reported to every client (`FileSetAside`) |
| `projects/arriving` | a session that moves to another project: the file of that project is stored with it first, and until that is known the session is in its own project, in memory and in what an export takes. From then on every version of the file has it, so its own project can be stored without it. Nothing waits for the move; a full disk moves nothing. A session found in two projects at the start stays in the first |
| `server/settings` | `ReloadSettings` (protocol 1.7, `FR-UI-007`): the worker reads the settings file again, one read at a time however often it is asked, and the daemon adopts it; frame pace, cursor, image and project limits follow at once, profiles and scrollback with the next session. A file that cannot be used changes nothing |
| `session/restart` | a session started again (`FR-SESS-006`): the new program gets the size, screen and history of the old one, on a row of its own, with nothing else the old one set: modes, keyboard and mouse reports, colors, tab stops, margins (`Terminal::start_program`). While the old terminal is lent to the worker the new output waits for it; that of a session that failed is refused when it comes back. A start that fails is told with its reason and command (`StartFailed`, protocol 1.8), and so is a command that begins or ends (`Command`, from `OSC 133`) |
| `server/recipe` | the startup recipe of a project for the settings (protocol 1.7, `FR-PROJ-007`): `SetRecipe` replaces it only if it still is the one the client saw; every request is answered with the recipe there then |
| `transfer`, `history`, `server/transfer` | exports and imports (protocol 1.5, WP-14, `FR-DATA-002`/`003`), one at a time. `StageProjects` copies the project files, and when asked each session's history as text with SGR colors, into the owner-only staging directory the UI's helper made below the data directory. `ImportProjects` ends an import a crash left, reads the settings that came along (they are adopted for every later session, the imported ones first), checks the staged projects again, against their limits too, numbers their sessions after the ones here and swaps the files all or nothing (`ferrum_config::swap`, backup `backup-<id>-data`; a half-done one is undone before the projects are read at start), holding the lock of its swaps, in slices of 16 ms, a file or a move at a time: a client that goes away before the rename that commits has it undone, in slices too, and after it the import is finished; meanwhile client changes are refused and the daemon's own project writes wait, the latest per file. Requests count against the rate and backlog limits of the other changes. Then the replaced sessions are closed and the new ones start one per turn; the terminal of each is lent to the worker, which reads its history back (printable text and SGR only) in 16 ms slices before the new shell's output |
| `logging` | `ferrumd.log` in the state directory, 1 MB x 3, no content, paths or environment values; `RotatingFile::open_named` gives the UI its own `ferrum.log` the same way |

Session ids are the session keys of the project files, so a restarted daemon (FR-SESS-008)
respawns each session under the same id in its last working directory (from OSC 7, else the one the
system told).

| | |
|---|---|
| Allowed internal dependencies | ferrum-vt, ferrum-scrollback, ferrum-proto, ferrum-config, ferrum-project, ferrum-pty, ferrum-platform (traits only in the library; real implementations are wired only in `src/main.rs`, ADR 0023) |
| Must never depend on | ferrum-ui, ferrum-render, ferrum-app, winit |
| `unsafe` | forbidden (`#![forbid(unsafe_code)]`) |

The authoritative edge table is `docs/spec/docs/04-repository-structure.md` §2, enforced by
`cargo xtask check-deps` from `xtask/deps-rules.toml`.

## Tests and benches

`src/server/tests/` runs the loop turn by turn in the test's thread, with a clock the test moves
and connections in memory. `tests/` runs a real `ferrumd` with real PTYs; the session child and the UI processes are the
test executable itself (`tests/support/`), so no installed shell is needed. `sessions.rs`:
AC-SESS-01/02 and the idle exit (never with a client connected, after the grace);
`kills.rs`: `kill -9` of the daemon, of the UI and of both, five times in a row each: the sessions stay or are
restored, and no lock, socket, spill or unfinished file of Ferrum is left; `ui_kills.rs`: the same with the real `ferrum`
(`cargo xtask memcheck`, `NFR-REL-02`); `src/server/tests/isolation/`: a panic injected in each port and in each guard around the terminal (`src/injected.rs`);
`flood.rs`: the 20-session scenario (hidden sessions get events only) and flood isolation
(NFR-PERF-04, p99 at most 10 ms, in the ordinary run; `cargo xtask flood --against <rev>`
compares with an earlier daemon, `docs/08` §8), and how often the real `ferrum` shows the flood (60 frames a second, by the same
command); `startup.rs`: from the launch of the real `ferrum` to its first frame, with and without a running `ferrumd`
(`cargo xtask startup`, `AC-PERF-05`); `idle.rs`: no thread of `ferrum` and `ferrumd` wakes up at rest, with the window in view,
without the keyboard and minimized (`cargo xtask idle`, `AC-PERF-06`); `scroll.rs`: every frame of the wheel through 10 000 lines
(`cargo xtask scroll`, `docs/03` §4); `cat.rs`: `cat` of 100 MB beside Alacritty (`cargo xtask alacritty`); `views.rs`: reflow on the worker that yields (output read meanwhile) and gives way to a newer size,
search across rewrapped rows, and the `ConPTY` resize repaint kept out of the history (ADR 0026
W6); `transfer.rs`: exports, replaces and merges with live sessions, a refused import, a crash in the middle, a 1.4 client; `alloc_frame.rs`: damage frames and the screen's top number allocate nothing (`dhat`);
`clipboard.rs`: selections, copies, OSC 52 and the removal of clips at the start and the exit, also one by a signal; `memcheck.rs`: the reference
scenario run by `cargo xtask memcheck --daemon-only`; `memcheck_ui.rs`: the same scenario with the
real `ferrum` showing a session, on the three OS with their own metric (`cargo xtask memcheck`,
`AC-MEM-01`; `--hidpi`, `AC-MEM-04`; `--idle`, `AC-MEM-02`; `--release`, `AC-MEM-03`), and the UI's process base without the window surface and the glyph cache
(`UI-BASE`, `docs/03` §2); `ui_windows.rs`: `ferrum` with several windows and what a second one
adds (`FR-UI-018`, `cargo xtask memcheck` too); `latency.rs`: keystroke to frame-ready of the real `ferrum` against
`ferrumd` on the fake PTY echo (`cargo xtask latency [--against <rev>]`, `NFR-PERF-01`,
`docs/08` §8); `soak.rs`: `ferrum` and `ferrumd` for an hour, the test driving random output,
resizes and attach/detach on the daemon side and the UI's script resizing its window, opening
and switching sessions and typing (`cargo xtask soak`, `AC-MEM-05`; void when the window was covered). The UI tests drive
`ferrum` with its test script (`support/ui_process.rs`) and wait on events: daemon
messages and titles the script makes a session's helper set, or the UI's exit. Two watch it from outside instead and look every
few seconds: `idle.rs`, and `memcheck_ui.rs` while it samples the memory. `benches/search.rs`: the search path over
10 000 lines (`docs/03` §4: at most 15 ms).
