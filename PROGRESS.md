# PROGRESS

Honest state of the build (`docs/spec/docs/12-build-order.md`). Numbers appear here only when measured.

## The first release candidate (branch `chore/release-v1.0.0-rc.1`)

The version is 1.0.0-rc.1, set by `cargo xtask release prepare`. A version with a hyphen was new to the packages; its audit found:

- `.rpm`: `cargo generate-rpm` refuses the hyphen, so the packages of Linux ended there. It is `1.0.0~rc.1` now, older than 1.0.0.
- AUR: `1.0.0_rc.1` is newer than `1.0.0` for pacman, so nobody would have been offered 1.0.0. It is `1.0.0rc.1` now.
- AppStream: a release candidate has `type="development"`.
- The changelog links its pull requests and names the requirements, has the sections *Security* and *Breaking*, and only tags of versions start a
  section.
- The environment `release` exists, with a reviewer and only for tags `v*`.
- Seen once in its CI: `an_import_a_reflow_and_a_long_search_all_go_on` failed on Windows, as the reflows waited 685 ms of at most 500. The test took 40 s there and 10 s an hour
  before on another runner with the same code of the daemon; it measures wall time on a shared computer. The limit stays.

Open before 1.0.0: the checks by a person on the three systems and the Typometer numbers. `MV-GATE-2` passed on macOS (below). The notes of
1.0.0 need the changes since the start, not only since the release candidate.

## The slow frames of a scroll (branch `perf/scroll-wakes`)

`docs/03` §4 wanted every frame of a scroll through 10 000 lines within 4 ms. **Since 2026-12-27 it is 99.8 % of them, and none over 20 ms** (maintainer decision Q-58,
ADR 0035): 6 of the 3 334 frames of a run may be over 4 ms. Measured with `cargo xtask scroll` on an Apple M2 **on
battery**, 3 334 notches a run, with other programs open:

| | runs | p50 | p99 | slowest | over 4 ms, by run |
|---|---|---|---|---|---|
| `main` (4e11ce79) | 1 | 2.19 ms | 3.73 ms | 18.46 ms | 23 |
| with the threads and the emoji of this branch | 2 | | | | 4, 5 |
| and the axes of `swash` | 2 | | | | 5, 4 |
| and found faces without hinting | 2 | | | | 2, 3 |
| and the marks with the next frame, with the measuring code still in | 2 | 1.94 ms | 3.03 ms | 7.39 ms | 2, 2 |
| this branch, before the audit | 6 | 1.70 to 1.91 ms | 2.62 to 2.69 ms | 18.76 ms | 0, 2, 0, 0, 1, 0 |
| with its corrections, deadline by time since a long sleep | 9 | 1.68 to 2.21 ms | 2.57 to 2.77 ms | 5.09 ms | 2, 2, 1, 1, 0, 0, 0, 1, 1 |
| deadline by work done | 2 | 1.69 and 1.70 ms | 2.59 and 2.61 ms | 3.93 ms | 0, 0 |
| where decoding counts as work too | 3 | 1.69 to 1.70 ms | 2.59 to 2.62 ms | 3.88 ms | 0, 0, 0 |
| **this branch now, without the deadlines** | 7 | 1.72 to 1.75 ms (5 runs) | 2.64 to 2.68 ms (5 runs) | 11.18 ms | 0, 4, 1, 3, 1, 3, 0 |

On mains power (`MV-GATE-2`), with the code as merged, three runs had 5, 0 and 1 frames over 4 ms, the slowest 7.13 ms, p50 2.03 to 2.19 ms and p99 2.78 to 2.82 ms: within the limit,
the first run by one frame. The
p50 says nothing about the change: the same code had 2.2 ms in four runs in a row and 1.7 ms in the next runs, for a reason that was not found.

- **A bug found on the way: the history of one session could show in another one.** The daemon reads the history of every session with one cursor, which knows
  the chunk it holds by its number, and each session numbered its chunks from 0. A chunk now has a number of its own in the process.
- **Late threads.** macOS wakes the three threads that a notch goes through 2 to 15 ms late now and then. With the policy of threads with a deadline the last 5 runs had none, but it is
  `unsafe`, and the maintainer turned it down: it is not in the code. The highest ordinary class did not help. These are the slow frames that are left.
- **A page over two chunks** decompressed both again at every notch (1.4 ms). The cursor keeps two chunks: one more buffer of about 80 KB, and the second one is freed when it is over 512 KB.
- **The first notch** painted the whole pane, for the scrollbar appeared beside the `…`; and the marks of the scrollbar came in a frame of their own, which took the
  buffer of the second notch. They now go with the next frame.
- **Letters seen for the first time.** `swash` kept the axes of the letter before, so a fallback face was prepared for hinting again after each Latin letter
  (1 to 2 ms on a slow core); an emoji too large for its cells was decoded twice. **A change to see:** a face that only the coverage search found is no longer hinted,
  as its preparation takes that time once per size. Chosen fonts, the generic families and the embedded one are hinted as before.
- One frame of 18.76 ms in one run has no known cause.
- Seen once: `a_client_learns_in_the_order_the_worker_finished` failed in a whole run and passes alone, as the path of its socket in the temporary directory of macOS was
  too long. The test is not of this branch.

## A menu for each session, and *Hide pane* (branch `feat/ui-session-menu`)

Asked by the maintainer after daily use (Q-60): what could be done with a pane had only a key or the palette.

- **Session menu**: right-click, the `…` on hover or `Shift+F10` on a row of the sidebar. It acts on the session of the row, not on the focused one.
- **Hide pane** stores the layout without that pane (`SaveLayout`, protocol 1.0), so the daemon did not change. Before, a click on a session without
  a pane already put it in the active pane, whose session then had none; that stays. *Show beside the others* is what `Ctrl/Cmd+Enter` of the quick
  switch does. A hidden pane gives the keyboard to the first one, as a closed one does.
- **The `…` of a pane** opens the same menu. It lies over the text. With something over a pane every row was painted again in a scroll; the pointer is
  nearly always over a pane, so now only the rows under the `…` are, and the others are moved as before (`Frame::covered`).
- **Lists of macOS.** The palette and the keybindings page leave out *Window menu*, which does nothing there (winit has none on X11 either, where the
  command stays: which display it is is known only at run time). Shortcuts show as signs (`⇧⌘↩`); files and searches keep the words. The embedded font has
  none of the signs: the first one shown scans the system fonts, off the UI thread, and is an empty box for about 70 ms, once per run. Menlo is now the
  first fallback of macOS: before, `↩` came from the emoji font and `⌘` took two cells. This changes the terminal of macOS too (the audit counted it): 77
  symbols without an emoji selector go from color to Menlo (`™ ☀ ♥ ✔ ❤ ⚠` and others) and 2 047 more characters now come from Menlo instead of another
  font. Real emoji do not change. The lookup added about 1.2 MiB in one measurement.
- **After the audit.** The menu of a session closes when the connection ends (another daemon numbers from 1 again); *Show all panes* only ends a zoom and
  *Zoom pane* only starts one, also with a single pane; a rename in the rail expands the sidebar, which stays so; no `…` over the panel of an ended
  session; the settings find a shortcut in any order of its words; a split whose pane was hidden before the daemon answered goes beside the focused pane.
- Measured on macOS (Apple M2, mains power, scale 1): `memcheck` 31.69 MB combined, 26.50 without the surface of the window; the repaint bench shows no
  change in its seven cases against `main` (dfeac001). None of them has something over the rows.
- PROVISIONAL (no chord in the request): `hide_pane` is `Ctrl+Shift+F5` (no letter is left) and `Cmd+Shift+H`; `session_menu` is `Ctrl+Shift+F10` and
  `Cmd+Shift+F10`.
- In the rail, a click on the right half of a project's chip opened its menu, as if the `…` of the wide sidebar were there. It now does what the rest of the chip does.

**Scrolling with the `…`.** `cargo xtask scroll` moved the pointer into the pane in the instant of the first notch. That shows the `…`, a frame of
its own, and the second notch then waited for the next frame: 13.9 to 14.2 ms on Linux in 3 of 3 runs, over the ceiling. With the pointer
in the pane before the first notch, as when a person scrolls, the slowest of 3 334 frames took 1.7 to 2.7 ms in 3 of 3 (limit 4). The limit
and the frames that are timed did not change. What stays: a frame asked for within about
two display intervals of the pointer coming into a pane may wait for the next.

## The size of `ferrumd` (branch `last-1`)

`ferrumd` went over the 3 000 000 bytes of `NFR-SIZE-01` with #201 and further with the moves; the job that measures it (`packaging`) is not one
of the required checks, so #201 was merged over the limit. From CI:

| Commit | Linux x86_64 | Windows |
|---|---|---|
| #201 | 3 005 040 | 3 003 392 |
| with the moves | 3 016 488 | 3 014 656 |

- What every change of a project shares is in the program once (`keep_change`), not once for each of the eight changes.
- `regex-syntax` and `regex-automata` are built at `"z"`. Search bench on Apple M2, in turns, 3 rounds: 5.80 to 5.90 ms by expression, 6.71 ms by
  text in both.
- Linux x86_64 is linked with `--icf=all`: functions that are the same are there once, as in every release for Windows. `--icf=safe`, tried
  before, folds next to nothing, since `rustc` does not say which addresses matter.
- Tried and not kept: `ferrum-config` and `ferrum-project` at `"z"`, 27 KB smaller on macOS arm64 and 10 KB larger on Windows.

`cargo xtask dist` on the runners without `regex-automata` at `"z"`: `ferrumd` 2 973 704 bytes on Linux (3 004 312 without the folding) and
2 998 784 on Windows. In a plain build `regex-automata` took 13 824 bytes more off on Windows. The final sizes are those of `packaging`.

## A line without an answer in Windows PowerShell, and the stack of `pty-io` (branch `pwsh-prompt`)

`powershell_reports_cwd_and_marks_prompts` failed once on Windows (run 51997417533): `cmd /c exit 3`, the second line it types, got no byte back
in 30 s. A stress (branch `pwsh-stress`, not merged; run 52002385190) typed six lines in each start, each at once after the prompt:

| Job | Starts | Lines | Without an answer | How it ended |
|---|---|---|---|---|
| 3 shells | 2 053 | 12 290 | 10 | after 410 s, at the limit of ten |
| 8 shells, 2 busy threads | not told | not told | 1 | the stack of `pty-io` overflowed |
| 12 shells, 6 busy threads | not told | not told | 0 until then | the stack of `pty-io` overflowed |

- **The line (R-18): Windows, not Ferrum.** In all 11 the whole line was in the input of the console and the shell waited on it; one more key ran
  it, and that key was at the next prompt. All were in Windows PowerShell without PSReadLine (*Cannot load PSReadline module*).
  Ferrum sent nothing between two lines: no resize, no focus event, no key in the form of `?9001h`, no answer to a query. A second stress
  with 8 and 12 shells and 4 busy threads (run 52004440517) had none in 24 894 lines; its logs do not say whether
  PSReadLine was there. The test now looks at the console's input when a line has no echo for 10 s in a shell without PSReadLine, and types a
  space only if the line is whole there. If the look itself takes over 30 s, the test fails and says so.
- **Why PSReadLine was missing.** Shown: the tests ran from PowerShell 7 and set the policy *Restricted*; run from `bash` with the same policy
  (run 52005324371), Windows PowerShell loaded its PSReadLine 2.0.0, so the policy alone is not the cause. Likely, not shown: `PSModulePath`,
  inherited from PowerShell 7, leads to the PSReadLine 2.4.5 of that one, and *Restricted* refuses it.
- **With PSReadLine** (that run, 12 shells and 4 busy threads, 64 KiB): 124 starts, 710 lines, 52 over 3 s, and ten over the limit of 15 s. All ten
  went on by themselves before the extra key: seven were still being painted and three were running their command. None is the case of R-18,
  in few lines.
- **The stack: Ferrum, larger now.** `pty-io` had 64 KiB, of which `std` keeps 20 for its overflow handler. Known, from the assembly for Windows
  in the profile that overflowed: when the thread drops the last session it drops `mio`'s poller, whose drop takes 32 928 bytes; every other
  function of `mio` and of ours on that thread takes at most 416. So about 8 KiB were left for the start of the thread and for Windows. Known, by
  reading: nothing there calls itself. Completions, notifications and drops go through loops, and a notification of the daemon only sets a flag and
  wakes its loop. The poller goes only with the last session *and* the backend, for `ferrumd` at its exit.
  Measured on Windows (run 52005324371): the thread uses 36 or 40 KiB to its end, a page more or less from run to run, with 1 session and with
  100, in 200 runs; with the 20 of `std` and the guard page that is all of 64, so it overflowed or not by a page. The same test with 64 KiB
  overflows, and so did the stress with 8 shells in that run. A stress of ten minutes for each (run 52004440517): with 64 KiB one of two jobs
  overflowed, with 256 KiB none (2 871 starts).
  The thread has 256 KiB, the least that `docs/03` rule 9 allows, and the test holds it to half of that, and to no more for 100 sessions than for
  1, give or take 8 KiB. The threads of `pty-exit` and of the X11 window manager have 256 KiB too.

## A move that loses no session (branch `move-safe`)

A move to another project wrote both files whatever became of the first, so with a full disk the session could be in neither after a restart.

- The file of the other project is stored with the session first. Until the worker says so the session stays where it is, in memory too, and
  every version of that file has it. Then the move is made and its own project is stored without it. No other request waits.
- If the first file cannot be stored, nothing is moved. Closing the session, removing the new project or a second move ends the first
  move; removing the old project makes it.
- If the second file cannot be stored, or the daemon ends between the two, both files have the session. The next start keeps it in the project that
  is first in the sidebar and stores that. This can be the old one although the window had shown the move; the session
  is not lost, but its name, folder and pane can be those from before the move.

Open:

- The window is not told that nothing was moved: the protocol has no answer to a move. The session stays where it was, and the log has the reason.
- A SIGKILL just after a session that was moving is closed can bring it back, as with any close whose file was not written yet.
- A client that asks for a layout with the session in its new project before it is told of the move is refused, and gets the stored layout. The
  window waits for it.

## Before the daily use (branch `ready-1`)

- *New project* in a narrow window: the recipe presets that do not fit beside each other get a row each, with their whole label. Where they
  fit nothing changed.
- A session that would go over `projects.limits.max_sessions` is not moved, and the status bar says why: by the keys, by a drop in the sidebar
  and by a drop on a pane. The window counts the sessions the daemon told it and takes the limit of the settings, which the daemon reads from the
  same file. A daemon before protocol 1.7 keeps the limit it started with, so it is asked as before.
- If `settings.toml` is edited by hand while Ferrum runs, window and daemon can have another limit until one of the settings is changed or both
  start again. The window goes by its own, the one that its page shows.
- A limit lowered below what a project has (sessions, folders, length of a name, sessions of its recipe) made the daemon refuse every change of that
  project: a session closed there was back after a restart, and one moved out of it was in both projects. Now a change is held to the limits only
  where it adds. A project read at the start was never held to them; a new project, a copy and an import are held to all of them, as before.
- What a limit refuses is said in the status bar, and not asked for: a new session (keys, palette, buttons, split), a folder and a new project,
  whose dialog stays open with what was typed. The notices begin with what happened and the limit, so a window 300 wide shows that much.
- The name of a recipe's session is held to `max_name_chars` where it is written: *New project* takes no more characters, the *Settings* say so in
  the field, and the daemon refuses it from any client and from an import.
- **PROVISIONAL:** the window cannot count what a quick terminal, the stored recipe of a project it opens or *Duplicate layout* start. When the
  daemon answers those without a session it says that nothing was started and that the limits may be why; the daemon's log has the reason.

Open:

- A daemon before protocol 1.7 keeps the limits it started with, and what it refuses without an answer is still only in its log.
- The window counts what it was told: of two requests sent at once, or from two windows, the daemon can refuse the second with a line in its log only (N2).
- Only the last request that starts something is remembered, so the refusal of the one before it is not told (N3).
- *Duplicate layout* is judged by the number of projects: if another window adds or removes one at that moment, the notice can be missing or wrong (N1).
- *New project* keeps the limits it was opened with, until it is opened again (N7).

## What the second run of the manual checks found (branch `session-label`)

R1-1 to R1-8 were seen fixed. New: **R2-1**, a running session took the name of another default profile as soon as the settings (or an import)
chose one. The daemon said "the default" of it, and the window looked up which that is each time. Now the daemon keeps the name of the profile
that really started, or of the login shell, and tells it in the field `Started` and `StartFailed` already have; nothing new is stored.

- A removed or renamed profile and an import change no name of what runs. A window opened later is told it too, also of a session that has
  exited. *Edit profile* follows the same name.
- The tooltip of a session that is over no longer counts its uptime on, and shows no process id.
- **L1** (audit): the name told is only a label. After a rename or a removal of the profile, dropped files and pasted images were quoted for the login
  shell, so a crafted file name could run a command in fish. Protocol 1.10 adds `SessionEvent::Program`, the file name of the program that really
  started, told to every client, and the quoting follows only that.
- A program that is no known shell gets the POSIX quoting, now in a form that fish reads the same (`env fish`, `wsl.exe`).
- The other uses of a profile's name were looked at: a recipe's command is typed as the user wrote it, a start takes its directory and its program
  from one look at the settings, and *Edit profile* only opens a page. None quotes anything.
- An older window (before 1.10) that connects is no longer told the process of a session that is over, which it showed as running.
- `PROVISIONAL`: with a daemon before 1.10 the shell is not known. Paths of letters, digits, spaces and `/ \ : . _ -` are pasted in double quotes,
  which every shell reads the same; for any other, and for two `\` together (a Windows network path), the status bar says that nothing was pasted.
- `PROVISIONAL`: a session started with the default profile still starts again (*Restart*, a restart of the daemon, an import of its project) with
  the default of that moment, and is named after that one. Its project file and an export say "the default", as before.

Open:

- The quoting is for the program the session was started with, not for another shell run inside it: with PowerShell or `cmd` started from another
  shell, or by a wrapper (`env pwsh`, `cmd /c powershell`), a crafted file name can still run there.
- *Edit profile* after a failed start opens the profile that failed, while *Retry* starts the default of now if the session named none. After a
  rename of that profile it opens the list of profiles.
- With a daemon of an older version the name still follows the default.

Seen fixed by script in run R3.

## What the first run of the manual checks found (branch `rc-fixes`)

The findings R1-1 to R1-8 of run R1 on the maintainer's Mac (`docs/manual-verification.md`). Each has a test in the suite.
The audit of the branch found six more points (B1 to B6), in the second table.

| Finding | Cause | Now |
|---|---|---|
| R1-1 Pasted images stay after a signal | SIGTERM, SIGINT and SIGHUP ended `ferrumd` at once | the loop waits for the signals too and leaves as when idle; clips and spill files a SIGKILL leaves go at the next start |
| R1-2 No ring after Enter in *Import theme* | the field stopped being edited but kept the keyboard | it stays edited; so do the fields of the shortcuts' import and export, and the lists of folders after their last *Remove* |
| R1-3 `Tab` skips what is out of view | the dialogs keep only what is in view, and `Tab` walked that | one function takes the elements of import, export, new project and add directory, and remembers all |
| R1-4 `compat.md` was not complete | nothing compared it with the terminal | `ferrum-vt` `tests/ignored.rs` sends each sequence of the page; the comparison with xterm's list had gaps, see B1 |
| R1-5 The 12th color is not visible | the label took part of the swatches' row | cells share the room when they do not fit; also the presets of the recipe in the narrowest dialog |
| R1-6 A session of a second folder cannot move | it kept the number of its folder | the same folder of the other project, else its first |
| R1-7 No pane has the focus after a move | the window kept the focus on the session that left | another session of the project it shows |
| R1-8 *not a folder* is cut away | the note was drawn after the path | the note takes its room first, the path at least a third of the row |

| Audit | Cause | Now |
|---|---|---|
| B1 `compat.md` still lacked sequences, 8 of them requests | the list was compared by hand once | compared again with `ctlseqs` of xterm patch 413, name by name, VT52 and Tektronix modes included. `CSI ... T` with five parameters no longer scrolls |
| B2 the page cited a test that did not send all it was cited for | the names were looked for anywhere in the page | the page and the test hold the same names, row by row, and the test compares all the state of the terminal; another test proves it sees each kind of change |
| B3 a signal could hang `ferrumd` for good | with 64 jobs queued behind one in progress the worker waited for room for its results and the daemon for the worker | the channel of the results closes first; the jobs left follow in order, and are done also after an error of the event loop |
| B4 a daemon deleted the new clips of another | it wiped `terminal.clips_dir`, which its lock does not cover | it wipes only the clips in its runtime directory |
| B5 the text on a second signal was not true | | corrected here and in `end_signal.rs` |
| B6 five behaviors had no test | | each has one |

Found next to them: Enter in the field of *Import shortcuts* replaced the user's shortcuts without the second press its button asks for.

`PROVISIONAL`, where the spec is silent:

- A session moved to a project that has not its folder belongs to the first one (the default of `FR-PROJ-003`) and still starts again in the
  folder it was in.
- The window keeps the project it shows when the focused session moves to another one. When it was the last, the project stays with none, as
  when it is closed.
- The same signal again while the daemon is ending kills it, so its files may stay until the next start. Another of the three does not.
- Pasted images in a folder the user chose (`terminal.clips_dir`) go when they are a day old, not when the daemon starts or ends: nothing tells
  whose they are. If no daemon runs then, they go at the next start.

A move that the limit of sessions per project refuses is told by the window since `ready-1`, above.

Also open, from the audit:

- A signal drops the changes that still waited for their turn (over 32 in a burst, or during an import), with a line in the log. None had been
  done, stored or answered.
- A long job in progress when the signal comes is finished first, so the end can take a moment.
- A move writes two files. A SIGKILL between them left the session in both projects; since `move-safe` the next start keeps it in one.

To see again by a person: MV-09-1 (moves), and the steps of R1-1 to R1-8.

## Dependencies of December (branch `deps-dec`)

In place of Dependabot's #173. The latest stable versions on crates.io on 2026-12-26 that are at least 7 days old, one commit for each library:
`mio` 1.2.6, `toml` 1.2.3, `memchr` 2.8.4, `rustc-hash` 2.1.5, `tar` 0.4.47, `zstd` 0.14.5, `getrandom` 0.4.4, `clap` 4.6.10, `tracing` 0.1.45
with `tracing-subscriber` 0.3.24, `smallvec` 1.16.7, `swash` 0.2.11 and `unicode-segmentation` 1.14.0. The fuzz lock files follow.

- **Security:** `zstd` brings the C library 1.6.0, which fixes CVE-2026-124851 (malformed data could expose uninitialized memory while
  it is decompressed; an import decompresses files of others).
- **Unicode 18:** of the three `unicode-*` crates `unicode-segmentation` was the one still at 17, and 1.14.0 needs the test files of 18.0.0.
  Rule GB9c now joins a consonant to the linker before it, whatever comes before. The width of single characters does not change; a chain of
  conjuncts after something other than a consonant is now one cluster, so at most two columns. The table of emoji drawn in color has nine
  more characters.
- **Left where they are, too new:** `rustix` 1.1.7, `libc` 0.2.192, `zstd` 0.14.6, `uuid` 1.30.0, `thiserror` 2.0.24, `lz4_flex` 1.0.0, `smallvec`
  2.0.0, `mimalloc` and `libmimalloc-sys` 3.7.3. **Left for a pull request of its own, a major version:** `windows-sys` 0.101.0.

| macOS, release, bytes | before (57917f01) | after (6171cc16) | contents of the sections |
|---|---|---|---|
| `ferrum` | 4 355 456 | 4 355 520 | +2 220 |
| `ferrumd` | 2 614 464 | 2 614 400 | -1 608 |
| `ferrum-update` | 1 817 264 | 1 817 280 | -716 |

`cargo xtask bench --quick` against 97606da0 (#195): all 27 within the limit. The parser was up to 8.7 % slower there; the same benches with a
build of each commit in turns, four rounds, show no difference, and Unicode text about 10 % faster. Not measured: sizes on Linux and Windows.

## Manual checks on macOS by script (WP-20, branch `rc-checks`, 2026-12-26)

Every macOS row of `docs/manual-verification.md` was gone through once on `a8d9caec`, on the maintainer's Mac, without a person: 22 passed,
48 partial, 5 failed, 31 pending. The nine findings (R1-1 to R1-9) are in that file, *Run R1*, with the way to see each; none was fixed then.
The hour of fuzzing per target (MV-GATE-3) is in run R3. The rest needs a person, a second display, other
systems or a published version.

Run R2, the same day on `deecc36c`: R1-1 to R1-8 are fixed, R1-9 (scrolling) stays. One new small finding, R2-1. Now 23 passed, 52 partial,
1 failed (MV-GATE-2) and 30 pending. R2-1 is fixed since (above); the rest needs a person.

Run R3, the same day on `44156ed1`: R2-1 is fixed, and a pasted path is quoted for the program that runs. An hour of fuzzing of each of
the six targets (MV-GATE-3) found nothing. Now 24 passed, 53 partial, 1 failed (MV-GATE-2) and 28 pending.

## Scrolling, the flood and the stall (branches `smooth` and `smooth-fixes`)

Traced stage by stage with a build that is not committed (each stage's time, processor time and core). Maintainer's Mac (Apple M2, 60 Hz,
mains power), release, the versions in turns.

**Scrolling (`docs/03` §4, `Q-58`).** Where the time of a notch went: the round trip for the rows 0.2 to 0.3 ms, no wait for a surface, and
the paint nearly all the rest. In a quiet state macOS runs the window's thread on the slow cores, although it asks for the class of
interactive work: there a paint took 1.89 ms (median) against 0.41. That state comes and goes, which is why runs differ so much. Causes, all fixed:

- Every notch painted every row. Now the rows that stay are moved in the surface (216 µs against 755 in the bench of the dense screen).
- 14 to 31 % of the frames got a surface 4 to 13 frames old, and the painter remembered 3, so it painted all of the window. Now 16.
- The bar that appears at the first notch repainted all of the window. Now only its pane.
- 30.1 s after the start `AppKit` saved the windows for its own restoration, which nothing in Ferrum reads, and held the thread up to 24 ms
  while it asked the window server for every window: in 6 of 6 traces, and in 2 of them a notch fell on it (23.7 and 25.3 ms). The
  earlier frames of 18 and 26 ms fit that, though those runs were not traced. `ferrum_platform::restoration` turns it off,
  with the setting `ApplePersistence`, which Apple does not document: if a macOS ignores it, only that pause comes back.

Every run of 3 334 notches with the final code of `smooth`, before its rebase, and no compiler beside it, by the cores it ran on (told by its p50):

| 3 334 notches | p50 | p99 | slowest | over 4 ms |
|---|---|---|---|---|
| `int-28`, slow cores, two runs | 2.83, 2.73 | 4.85, 4.87 | 8.47, 9.85 | 311, 279 |
| `int-28`, slow cores, four more, only the slowest frame kept | | | 23.85, 10.89, 6.52, 13.26 | |
| `smooth`, slow cores, seven runs | 1.61 to 2.02 | 2.77 to 3.41 | 5.70, 9.04, 9.77, 6.13, 7.09, 12.45, 4.73 | 9, 11, 9, 6, 12, at least 8, 4 |
| `smooth`, slow cores, four more, not all counted | 1.94 in one | 3.30 in one | 7.53, 9.57, 11.74, 9.88 | |
| `int-28`, mostly fast cores | 0.76 | 3.50 | 5.25 | at least 8 |
| `smooth`, fast cores, six runs | 0.47 to 0.71 | 0.85 to 2.71 | 3.60, 2.29, 1.80, 6.00, 4.14, 7.51 | 0, 0, 0, 2, 1, 5 |

So the limit is not met. Fewer frames are over it than before, but some are in half of the runs on the fast cores and in every counted one on
the slow cores. With compilers beside it, runs of the same code had 1, 2, 3, 12, 36, 37 and 95 frames over, the slowest 28.86 ms. Three more had
3, 28 and 70 over while another job kept the machine busy on purpose, and are no evidence.

What is left over 4 ms: the first notch after a rest (3 rows painted, cold), often but not always the same few notches (77, 99 and 494, with
6 to 9 rows; probably glyphs drawn for the first time, not proven), and threads that macOS wakes 2 to 7 ms late. The class of interactive
work for the `ipc` thread, measured again on the slow cores, gained nothing (p99 3.19 and 3.34 ms with it, 3.19 and 3.18 without) and is left out.

**Flood (`NFR-PERF-04`, `Q-57`).** The three surfaces were held because the window painted 77 to 83 frames a second on a display of 60. Each
title of the flood, about 50 a second, had a frame of its own between two of the daemon's, and 14 to 31 a second were refused. `docs/02` §6
allows one frame per refresh of the display. Now a shown frame takes one interval, and what comes in it waits for the next or goes with the
next rows: 60.00 painted and 0.04 refused. That holds for all of the window: the rows of a second pane wait too (`smooth` painted them at
once; tested with a clock of its own, and measured in the next section). Only what is typed never waits, also text being composed with an input
method or typed into the search, a dialog or the palette. The interval is the display's: of the window's monitor where the presenter does
not know it (Linux, Windows), asked again when the window moves, and 60 Hz only when the monitor does not tell.

| Frames a second, three rounds in turns | | | |
|---|---|---|---|
| `int-22` | 60.00 | 57.80 | 60.00 |
| `int-26` | 53.24 | 59.89 | 59.66 |
| `int-28` | 51.43 | 60.00 | 60.00 |
| `int-28` without *keep half an interval between two frames* | 54.68 | 53.59 | 53.90 |
| `int-28` with `gates-2-retry` | 60.00 | 60.00 | 60.00 |
| **now** | **60.00** | **60.00** | **60.00** |

Nothing between `int-26` and `int-28` made it worse: every older version falls below 60 in some runs. `gates-2-retry` is not needed.

**The stall of `latency`.** Most likely a covered window. That happened once by itself in a trace: macOS said the window was covered 6 ms after a notch, nothing
was painted for 39.4 s, and the frame came 0.1 ms after macOS said it was in view again. With another window put over it on purpose the same
happens (4.7 s, then painted 3 ms after). For the run of 8 878 ms itself there is no trace. No lost wake-up or request was
found by reading the code. Three runs of `scroll` never ended. In the one looked into, the Terminal lay in front of all of the
window. Now `latency`, `scroll` and `flood` stop at once and fail with "nothing was measured: the window was covered", also when it stays
covered (6 to 7 s, not 300), and tell the times from before the cover. `startup` and `soak` do the same: a covered soak used up
its rounds without a key sent, and passed. Tried with a real soak that a window covered for 5 s: it fails as void. App Nap was not tested.

The test script kept the time of the key before armed, so the measured app turned without a pause until each frame was there. It slept, as it does
for a user's key, until the branch `echo-time` gave the timed key its old wait back (the next section); a timed notch still sleeps.

Gates, `smooth` rebased onto `stack` (209afc27) with builds of others beside most of them, and `smooth-fixes` with no compiler beside
it, except in half of the first run of `scroll` and of one of the flood:

| Gate | Limit | `smooth` | `smooth-fixes` |
|---|---|---|---|
| `xtask scroll` | every frame within 4 ms | **fails**: 1 and 2 of 3 334 over (slowest 4.15 and 9.19 ms); before the rebase 6 and 12 | **fails in 3 of 3 runs**: 2, 5 and 6 over (slowest 8.92, 6.79 and 10.42 ms; p50 1.54 to 1.62, p99 2.55 to 3.03) |
| `xtask flood`, window | 60 | 60.001, 60.003 | 60.001 to 60.003 in 6 runs, **59.999 in 1, which fails** |
| `xtask latency` | p50 4, p99 10 ms | 0.23 and 4.38 ms, 0.18 and 1.85 ms; p99 7.3 to 7.6 in five rounds in turns with `int-28` (7.1 to 7.6) | 0.49 and 7.12 ms |
| `xtask startup` | cold 250, warm 120 ms | slowest of 10: 180 and 98 ms | 179 and 103 ms |
| `xtask idle` | no wake-ups | 0, in every state | 0, in every state |
| `xtask memcheck` | combined 50 MB | 32.5 MB | 32.6 MB |
| `xtask memcheck --idle` | window 22, daemon 8 MB | 19.97 and 2.90 MB | 20.06 and 2.92 MB |

The run of the flood at 59.999 lost no frame (the longest wait between two was 19.3 ms). The daemon sends one every 16 666 µs, 60.002 a
second, so the gate has a margin of 1 in 25 000, and frames that come half a millisecond later at the end of 10 s than at the start use it
up. In five rounds in turns, the window of `smooth` and that of `smooth-fixes` had 60.002 in every run. Six more runs are left out, one of `scroll` with no frame over
and five of the flood: another job loaded the machine during them, and they were repeated.

A soak of 9 minutes passed, before a soak had to measure for 24 minutes (the memory goes up and down with the size of the window, 41 to 84 MB). One of 3 minutes fails its growth check, as
before: the histories still fill. The hour of `AC-MEM-05` was not run.

In CI the slowest frame of `scroll` with `smooth` was 1.69 ms on Linux and 1.66 ms on Windows. Not measured: a display above 60 Hz.

**A lock on the settings files held too long.** A test of the settings failed now and then in full runs. `flock` lasts as long as any copy of
the open file, and a program that another thread is starting has one until it runs. So a lock given back was held a moment longer, and the
next change waited 10 ms and was stored then. The order was never lost, only the test did not expect the wait. The lock is given back
explicitly now.

## The time of an echo, and the flood beside the focus (branch `echo-time`)

**The comparison with `main` failed on Linux (`AC-PERF-01`), and the script was why, not the product.** Two changes to the test script on
the branch `smooth`:

- The slowest key took 17.3 to 17.5 ms in every run: always the first timed one. It came right after the echo of the last untimed key, so
  the daemon held it for the rest of its frame interval. It comes a typing interval later now, as in `main`.
- In `main` the event loop turns without a pause while a timed key waits for its echo. Since `smooth` it slept, and to be woken costs
  25 to 80 µs on Linux: the same `main` with only that changed goes from 211 to 236 µs (p50) on one machine, and from 331 to 410 on another.

Measured the same way on both sides, the p50 is within the 10 %. The pooled ratios, with the 95 % lower bound that the gate takes:

| `xtask latency --against` | Run | p50 | p99 |
|---|---|---|---|
| both sleep (`main` changed for it) | 51867760393 | 0.978 (0.908) | 0.980 (0.910) |
| both turn, `main` as it is, four machines | 51869508599 | 1.059 (1.029), 1.017 (0.976), 1.032 (0.965), 1.043 (1.018) | 0.777 to 0.940 |
| the same, with the daemon's savings below | 51872658247 | 1.054 (0.859), 1.009 (0.991), 1.047 (0.992), 1.137 (0.830) | 0.851 to 1.107 |
| the same, the last code | 51874355899 | 1.214 (0.800), 1.051 (1.041), 1.070 (1.015), 1.250 (0.987) | 0.848 to 1.012 |

The gate passes in all twelve against `main` as it is; the slowest key of any run took 2.8 ms. Where the p50 is above 1.10 the bound
is far below it, which fits a noisy machine but does not prove one (1.250 with 0.987 least of all). On the others it is 1 to 7 % slower than
`main`, and that was not explained to the end.

**So the timed key turns again, and the number is not what a user gets.** A real key finds the app asleep and pays for the wake-up too, by
the figures above 25 µs more on one machine and 79 on the other. The comparison of two revisions does not
tell that. Without a revision `xtask latency` holds the same number against 4 and 10 ms, and the wake-up is far below what is left to either.
`scroll` keeps the sleep: `main` cannot time it, so it is compared with nothing.

**What was ours, and what was taken back.** With both asleep, our p50 was 11, 7 and 14 µs above that of `main` on three machines and 11 below on one, in
the window and the daemon alike. Counted, a key cost the daemon 262 258 instructions, and 247 786 in `main`. It is 52 656 now (run
51949108824): each read from a client cleared 64 KiB first, three times a key, and the hash of a changed row called the hasher six times a
cell. The p50 does not show it beyond the noise. The window's 13 000 more a key, of 492 000, come after the frame is shown and are left.

**A flood beside the focused pane was shown at 58 frames a second (`NFR-PERF-04`)**, found by the verification of `smooth-fixes`. Its rows wait
for their turn, the app woke a little late for it, and the next turn was counted from then, so the delays added up. It is counted from the turn
now; a frame half an interval late or more starts anew. The window also took 16 666.67 µs for an interval and the daemon takes 16 666: one
length now. `xtask flood` times both forms in one run, and the slower one counts. In turns, on the Mac:

| Frames a second | | | |
|---|---|---|---|
| beside the focus, before | 58.71 | 58.11 | 58.01 |
| beside the focus, now | 60.001 | 60.000 | 60.000 |
| with the focus, both | 60.002 | 60.002 | 60.002 |

On Linux in CI: 60.002 with the focus and 60.003 beside it.

The gates on the last code, on the Mac, no build beside them (the first run of each had Spotlight at work, load 5 to 11):

| Gate | Limit | Runs |
|---|---|---|
| `xtask flood`, beside the focus | 60 | 60.000, 60.000, 60.001, 60.000 |
| `xtask flood`, with the focus | 60 | 60.002, 60.002, 60.003, 60.003 |
| `xtask scroll` | every frame within 4 ms | **fails**: 2 and 4 of 3 334 over, slowest 7.79 and 4.79 ms |
| `xtask latency` | p50 4, p99 10 ms | 0.58 and 6.95 ms; 0.48 and 6.74 ms |
| `xtask startup`, warm, slowest of 10 | 120 ms | 107, 107, 107 (the 114 to 131 of the verification were the load) |
| `xtask startup`, cold | 250 ms | 180, 178, 179 |
| `xtask idle` | no wake-ups | 0 in every state; **failed** once before, with the user at work, see below |

**`xtask idle` failed once, most likely because someone used the Mac.** The window in view had no 120 s without a wake-up in 365 s: 560 of
them came within 116 s. The system's log has six changes of the keyboard's focus in that run, and the trackpad in use. Repeated on the same day (branch
`echo-tests`) with nobody at the machine for half an hour, it passes: 0 in 121 s in view, 0 in 33 s without the keyboard. In the minimized
state the user came back, as the time of the last input shows; there were 42 and 143 wake-ups in 22 s, then 0 in 33 s once the input
stopped. A traced build at rest had no timer of Ferrum's set, and no event for the window came with the wake-ups that were left. Those come
about 30 and 60 s after the start, a few each time, probably from `AppKit`; which part of it was not found. The gate needs a Mac that nobody uses.

**The margin of the flood gate is thin.** 60.000 is no lost frame: in a trace of 1 479 turns none was missed, each frame at most 2.0 ms after
its turn. macOS wakes the app in step with the display, 60.000 a second, and not at the turn, 60.002. So a run of the gate can end
at 59.999 with every frame shown. One of eleven more runs outside the gate did, with the focus,
as one of seven did before (`Q-57`); beside the focus those had 60.000 to 60.003.

`ferrum` on Linux x86_64 has 5 953 792 bytes, of 6 000 000. Not measured: a display above 60 Hz, and memory again.

## Miri in the nightly (branch `nightly-miri`)

The scheduled run on `main` 51932239921 failed in two Miri jobs.

- **`ferrum-config`**: Miri cannot sync a directory, so the first swap test ended the job and
  nothing after it had run since the swap came. The ten swap tests that sync one are left out, and
  the one that starts `mkfifo`. Behind them, four tests took from 12 minutes to more than the 58 at
  which two were cut off (all of Unicode, every field of the settings; two writers at once, hostile
  theme files) and now have fewer cases under Miri.
- **`ferrum-ui`**: 108 of 363 tests in the 60 minutes. The slowest have fewer cases or a smaller
  screen under Miri; the two on pastes of megabytes and nine more that draw `tiny-skia` tiles are left
  out. The tests run in three jobs, a third in each; the limit stays at 60 minutes.
- **Proof**: run 51956180577 (those jobs only, on a temporary branch): `ferrum-config` in 16 minutes
  (100 passed, 11 ignored), `ferrum-ui` in 17, 29 and 20 minutes (407 passed). The test of every
  letter was shortened again after it (670 s to 28 s, run 51959483425). What is left out or shortened
  under Miri runs whole in `ci.yml`.

## What the verification of those fixes found (branch `verify-fixes`)

- **The daemon slept on what a late step of its turn left to do.** When one of two Ferrums on a session went, the other got its size
  back only when something else woke the daemon: after 1 s in the test, up to 30 s by the code. The 24 steps
  were gone through for the same: a session that fails while its prompts are listed was told as late (an internal error, never seen).
  A size to apply and events to deliver now count as pending when the daemon decides how long to sleep.
- **A window without the keyboard could still claim the size**, with a pane that a zoom hid or that waited for its first screen. A
  claim that was not told yet ends with the keyboard. A project switched, a split and a restored window claim only with it.
- **Each frame asked X11 whether the window is minimized**, which waits for the server and allocates. Only a window found minimized asks.
- **The later choice wins over all windows.** A choice counts for the window it was made in and for the one that shows it. What would
  bring another window to the front, a new one included, gives way to any later choice and is only in the sidebar then. PROVISIONAL,
  as below.

Not verified: two Ferrums on one session by hand (MV-16-17), and the question to X11 on a real server.

## What the logs of the soak showed (branch `late-rows`)

- **"row cells take more than the 50 columns of the row" was a defect of the daemon.** A reflow of over 1000 lines that
  gives way to a newer size leaves the terminal at the size in between, which no client was told. A frame that was due then
  went out as damage of that width. The window dropped the message from the first row that did not fit: rows moved by the
  scroll, the rest and the cursor old. The snapshot at the end of the next reflow, which always follows, put it right, so
  nothing stayed wrong for longer than that reflow. History rows are cut to the screen's width and were never too wide.
- **A second cause had no such repair** (branch `row-cells`): a session that failed while a size waited got a terminal of that size, and no
  client was told. Started again, its rows were refused until the next change of size or the next attach. Found in the code, not seen in a log.
- **The fix for both is in the frame itself**: it is a snapshot whenever the terminal has another size than the one the client was
  told last. 3 000 rounds of random sizes and output, three times: one message of a wrong width each time on
  b399a5f3, none with it.
- The message stays a warning: a row that does not fit its snapshot is again a defect of the daemon.
- **A new session took the keyboard from a session chosen after asking for it.** The later choice wins now: a click or key
  that goes to a session or project, also the one on screen (the soak pressed `Alt+1` in session 1). A split and a drop
  are made all the same, without the focus. With no choice in between, or when only the shown session ended, the new one
  takes the focus as before.
- PROVISIONAL: the spec does not say who wins (`docs/09` §2 has only the click). An edge stays: a click into the pane that has the focus is no
  choice, nor is going to another window without choosing there. Over several windows: `verify-fixes`, above.
- Scripts of the tests: only the soak goes on right after asking for sessions, and it chooses its own next, which now holds.
  The others wait for the text of the session they type into.
- **An answer could come after a change made later.** `sessions_closed_during_an_import_end` failed once on Linux (run
  51831482357): the project's removal, which waits for the import, was told before the import's answer. The import had
  happened and nothing was lost. The worker's answers waited for the end of the loop turn while project events went out at once, so with a slow
  loop both were in one turn. An answer goes out in its place now. 60 runs under load did not show it here; with a delay in
  the loop the test failed 3 of 3 times without the fix and passed 3 of 3 with it.
- **The size of a session that two Ferrums show** (audit, finding 5) is decided by the daemon, which knows both panes; a
  window cannot know of the other. A window tells the size of its pane, and the same size again when it gets the keyboard:
  that is the claim. The last claim decides; when that window goes, the one before; with no claim, the client that came first.
  No message is new, and one window alone behaves as before. A window that opens takes itself to have the keyboard until the
  system says that it has not.
- **A window restored on X11 without the keyboard stayed blank** (finding 4): a frame that the system asks for shows it.
- A soak of 3 minutes on the Mac with the first two fixes logged no row that did not fit. It is too short to judge memory:
  the histories were still filling, and its growth check failed for that.

Not verified: two Ferrums on one session by hand, and the restored window on a real X11 desktop.

## A terminal with no output on macOS (branch `pty-zero`)

`large_output_integrity` (PT-18) read 0 bytes once in 42 runs. The likely cause is a race of macOS that Ferrum set off: a session
leader that dies with unread output waits until its master is closed, and only then hangs up the terminal, by number.
`close` let go of the number at that moment, so a terminal that opened right then, in Ferrum or in any other program, was hung up:
reads end at once and the program cannot write. `ferrum-pty` now keeps the slave until the child is reaped.

Measured on this Mac, 4 processes that close `yes` through `ferrum-pty` beside 4 that open terminals, 3 runs of 20 s each:

| | Closings | Terminals hung up at birth | Spawns that failed |
|---|---|---|---|
| Before | 38 330 | 25 | 47 |
| After | 39 556 | 0 | 0 |

A C program without Ferrum shows the same. Not proved: that the one failure of PT-18 was this; the test itself never
failed again. It now says how the reads ended and the state of the program.

**An open that never returned (branch `pty-fixes`, `R-17`).** That fix did not end another fault of the same race, also through
`ferrum-pty`: `openpty` could stay for ever in one call, the grant of the terminal, which would have frozen every session of the
daemon. The kernel asks for the call to be restarted each time, so the thread repeats it; a signal is handled and does
not end it, and a descriptor changed to `/dev/null` does (1 of 1 in the C program). So the grant runs on a thread of its own for
250 ms at most, and then another terminal is opened, three in all. **The loop, and so every session, waits up to 0.75 s in the worst
case**, far over the 10 ms of `NFR-PERF-04`. The open that failed with -6 is tried again too.

| 4 threads that close `yes`, 4 that open terminals, 12 s, 5 runs in turns | Before | After |
|---|---|---|
| Runs that never ended | 3 | 0 |
| Opening a terminal, median (3 × 1 200) | 1.02 to 1.03 ms | 0.16 to 0.18 ms |
| Starting a session, median (3 × 600) | 1.71 to 1.79 ms | 0.95 to 1.09 ms |

In 14 more runs with the new code the limit was never reached, so it was proved only with a grant made to never
return (reached since, see below). In the C program a real one ended 0.13 ms after another thread changed its descriptor. In one run of the stress a start failed
and its message was lost, probably for what follows. It is faster because `portable-pty` is not used on macOS any more (`rustix`, the escape hatch of `R-05`).

**A program that was there and "not found" (branch `pty-last`).** The verification found the step: the child's `TIOCSCTTY`, before the
`exec`, fails with "not found" when the terminal is at fault. The steps between `fork` and `exec` now report errors that cannot be taken
for one of the program, and the program, which has not run, is started again on another terminal.
Beside processes that close a terminal and exit at once, none of 213 000 starts failed (before, 5 of 120 000). In the 137 000 of them
that record it, two were refused their terminal and one could not open it, and all three started on the next. One grant went past the
limit there, the first in Ferrum's own code, and the next terminal opened.
This fits the 3 failures of the contract suite within 17 s and the one of PT-22, whose step was not recorded, so that is not proved.
Without descriptors left, the thread of the grant stayed at a full core past its limit: `/dev/null` is opened before it now.
The maintainer decided on 2026-12-25 that `rustix` opens the terminal on macOS, with that wait (`docs/14` Q-59, ADR 0034).

Open:

- Another program that closes its terminals this way can still hang up one of Ferrum, and so can Ferrum if it exits before a
  program it ended is dead: 6 of 430 000 terminals beside processes that exit right after a close.
- `a_closed_terminal_is_kept_until_its_program_is_reaped` failed once beside the C program that opens and closes terminals, and its
  message was lost. Not seen again in 2 900 runs, 2 100 of them beside the same program. Its start is tried again now, as a session's is.

## What the measurement jobs found (branch `ci-gates`)

From the CI runs 51805518265 and 51810824200. **One gate asks less on Windows than
before, by decision of the maintainer (2026-12-25, ADR 0033)**: with the window in view it asked for 120 s of all threads on every system
(Q-30), which never passed on Windows; now Windows asks for 30 s of all threads and 120 s of the threads of Ferrum. The 30 s of
`AC-PERF-06` are asked everywhere, as they were, and no other limit changed. Fixed; the three in Ferrum have a test that fails without it:

| Found by | Cause | Now, on the runners |
|---|---|---|
| `AC-PERF-06` minimized, Linux: 3.3 wake-ups a second for 240 s | **Ferrum**: `winit` does not tell on X11 that a window was minimized, and it keeps the keyboard, so its cursor blinked unseen. The timers that repeat now ask first | 0 in 30 s; restored, it painted 10 of 10 times (`openbox`) |
| `AC-PERF-05`, Windows: the launch test never ended | **Ferrum**: a daemon started by a window inherited its output, so whoever started the window waited as long as the daemon lived | cold with the session: medians 84 to 94 ms (250); warm first frame 63 to 67 ms (120) |
| `AC-PERF-06` without the keyboard, Windows: "disconnected waiting for welcome" | The test: it started a second daemon, and a user has one there (`docs/10` §2). Both windows use one now | 0 in 31 s |
| The case above once fixed, Linux: 200 wake-ups a second in both windows and the daemon | **Ferrum**: two windows of different sizes on one session (`ferrum` started twice) answered each other's size for ever. A size is told once, and again with the keyboard | 0 in 30 s |
| `a_project_opens_in_a_new_window_and_moves_between_them`, Windows, now and then | The test: two titles within 13 ms, of which the daemon tells the last. No wake-up was lost, and it has nothing to do with the launch | old script 23 of 25, new 60 of 60 |

- PROVISIONAL: a session shown by two Ferrums has the size of the window that got the keyboard last; the spec says nothing of it
  (how it is kept: `late-rows`, above).
- Wayland tells nobody that a window is minimized: the cursor of one that keeps the keyboard goes on blinking there.

**`AC-PERF-06` in view on Windows: the wake-ups were the system's.** A kernel trace (context switches with stacks) from
before the start to the end: from second 20 to 363 none of the seven threads of Ferrum (`main`, `ipc`, `softbuffer`'s; `main`,
`pty-io`, `pty-exit`, `daemon-worker`) ran once. What ran, inside both processes, were threads that Windows makes:

| Second | Thread | Why |
|---|---|---|
| 32, 62, 69 | `ntdll` thread pool, from the start of the process | the pool ends its idle threads |
| 66, 125 | `combase` RPC worker | its own wait ends, then the thread |
| 92 | `ntdll` thread pool | `rpcrt4!PerformGarbageCollection`, a timer of the RPC library |
| 203 | the same threads | the pool ends them after 111 s |
| 302 | `ntdll` thread pool | timers; whose was not found out |

The gate asks for both now (ADR 0033): no wake-up of any thread for 30 s, on
every system; and in view for 120 s, on Windows of the threads of Ferrum, elsewhere of all. A thread is the system's only if it
started in `ntdll` or `combase`; any other is ours, also an unknown one. The wake-ups of all threads
are printed until the watch ends, also after their 30 s are met.

- On windows-latest it passed 3 of 3 times in view, and once in each other state. With a timer of 60 s put into a thread of
  `ferrum` it failed: the 30 s did not see it, the 120 s did.
- What it cannot see: a timer of over 30 s that Ferrum sets in the thread pool of Windows, which looks like the system's. It sets none.

Not verified: a minimized window on KDE, GNOME or Wayland (MV-16-15 and 16); two Ferrums on one session by hand.

## Exits of programs on Windows (branch `win-exits`)

The first CI run of everything together found that no exit was told on Windows.

- **Defect, in Ferrum**: a program that ended there stayed "running", with no exit code and no *Restart*, until another
  session started. The exit watcher of Windows notifies from its own thread, and that woke the loop without saying why;
  only the descriptor of Unix did. It was so since the first daemon. The unit tests set the flag by hand, which hid it;
  `an_exit_that_the_watcher_notifies_of_is_told` goes through the notification and the poller, on every OS.
- **Input is not lost on Windows**: a line written before ConPTY's cursor query is answered, with the answer or after it
  reached a plain reader, `cmd.exe` and Windows PowerShell in 72 of 72 tries (build 26100). Startup commands of recipes
  are typed that early.
- On windows-latest `every_exit_is_told_and_the_session_starts_again` passed 7 of 7 times, and all 321 tests of
  `ferrum-daemon`, `ferrum-pty` and `ferrum-testkit`.
- **`every_exit_of_a_shell_is_told` on Linux was the test's fault**: the `/etc/zsh/zshrc` of Ubuntu runs `compinit`, which
  on the runner asks whether to go on with insecure directories. The answer took the first letter of the line, with and
  without our shell integration; the rest ran. bash kept lines typed early in every variant. The test turns
  `compinit` off and names the shell, line and round when it fails; it passed 6 of 6 times on ubuntu-latest.

Not verified: other builds of Windows, PowerShell 7, and the app's window on Windows.

## The empty window below its limit (branch `window-floor`, on tag `int-22`)

`AC-MEM-02` on macOS **passes by its metric**: the system's allocator now offers what `AppKit` frees to macOS (ADR 0031, accepted by the maintainer on 2026-12-25).
**Of the 4.3 MB less, about 0.4 MB leave RAM at once. About 3.9 MB stay there, free and marked for macOS to take back when it needs
them, and `phys_footprint`, the metric of `docs/03` §1, does not count those.** Counted, the window would be at 24.5 MB, above the limit:

| In front, one empty session, two runs each | Without the mode | With it |
|---|---|---|
| Footprint | 24.86, 24.87 | 20.63, 20.55 |
| The system's heap: counted | 10.73, 10.76 | 6.44, 6.44 |
| The system's heap: free, marked, not counted | 0, 0 | 3.96, 3.78 |
| Resident size | 103.9, 104.0 | 103.8, 103.4 |

It was not tried that macOS takes them when memory is short. All measurements: maintainer's Mac
(Apple M2, macOS 27.0.1), release, `phys_footprint` in decimal MB, old and new in turn, on battery, load 3 to 10:

| | `int-22` | Now |
|---|---|---|
| One empty session, scale 1, behind another app (limit 22) | 22.89, 22.87 | **18.56, 18.61** |
| The same in front, opened as an app (`open`), median of 12 samples | 24.81, 25.05, 24.89 | **20.24, 20.32, 20.25** |
| The same in front, the most of the samples (a second surface while the cursor blinks) | 30.02 to 30.25 | 20.28, 25.56, 25.46 |
| One empty session, scale 2, in front (no limit) | 40.57, 40.91 | 36.19, 36.19 |
| Reference scenario, scale 1, both processes (limit 50) | 38.19 | 33.31, 33.65, 33.92 |
| Reference scenario, scale 2, both processes | 53.72, 55.84, 56.38 | 50.30, 51.48, 50.27 |
| The same without the surface (limit 42) | 32.99, 35.10, 35.64 | 29.56, 30.74, 29.53 |
| Returned after nine of ten sessions close (at least 70 %) | 131 % | 91 % |

Three more runs were void, since another window covered theirs: two of `int-22` in the reference scenario, one of the new empty session.

What it costs, the same way:

| | `int-22` | Now |
|---|---|---|
| Warm start, first frame, 3 × 10 launches: medians, slowest (limit 120 ms) | 92, 95, 94; 99 | 92, 94, 94; 98 |
| Cold start with the session: medians, slowest (limit 250 ms) | 160, 160, 160; 167 | 161, 161, 163; 171 |
| Warm start with a load of 6 to 10, 4 × 10 launches: medians, slowest | 131, 106, 107, 101; 186 | 124, 108, 111, 110; 159 |
| Keystroke to frame, 4 runs: p99 (limit 10 ms) | 7.4, 1.8, 7.3, 1.8 | 1.9, 7.2, 1.8, 6.9 |
| Window that shows the flood, 8 runs: median (limit 60 fps) | 57.8 (51.7 to 60.0) | 57.9 (51.6 to 60.1) |
| CPU time of the window in 6 of them, median | 14.4 s | 15.5 s: noise, see below |
| Wake-ups and CPU at rest, in view and minimized | not run | 0 and 0.00 % |

**The flood is below 60 fps in most runs of both versions on battery**; it was not repeated on mains power.

The 8 % more CPU (11 % more instructions) were first put down to the allocator's mode. A controlled test does not confirm it: one
program, only the mode different, in balanced order, medians without and with it:

| | Without the mode | With it |
|---|---|---|
| Flood, 8 runs each: instructions, billions (range) | 127 (106 to 149) | 124 (101 to 131) |
| CPU time | 15.0 s | 14.7 s |
| Frames a second | 57.2 | 57.3 |
| 300 keys, 4 runs each: instructions, billions | 3.02 | 3.07 |

A profile of the flood has the allocator in 5 of some 5500 samples of the main thread, so nothing was changed there. Runs
with the same mode differ by more than that.

What was tried in the bare window (`window_floor`) and not kept is in ADR 0031. The one large saving left is the surface: strips
would save about 3.7 MB at scale 1 and 15.6 MB at scale 2 in an empty session, against `docs/11` §3 and ADR 0029.

Open items / not verified:
- macOS 12 to 26 and Intel Macs: the setting is not in Apple's manual; one that ignores it is over the limit as before (MV-GATE-6).
- The repaint bench was not run: neither `ferrum-render` nor `ferrum-ui` changed. Nothing changes on Linux or Windows (`cfg`), not built there.
- The start with the `Info.plist` of the package was tried in bundles made by hand, not in the `Ferrum.app` of `cargo xtask dist`
  (MV-GATE-7).

After the audit (branch `floor-fix`): the restart has a mark that does not depend on the environment, so it happens at most once; the
environment stays byte for byte; tests hold both places that set the mode.

## Clashes between the joined packages (branch `joins-fix`, on tag `int-16`)

A review of the joined tree found ten clashes, J1 to J10. Each fix has a test that fails without it.

| | Clash | Now | Covered by |
|---|---|---|---|
| J1, J2 | The daemon dropped what came over the rate limit or during an import, without a word: with more than 32 sessions, or an import under way, programs went on after *Close* or *Quit* and the app waited for ever | Closing a session never waits. Every other change (sessions, projects, layouts, names, recipes) waits for its turn, also when its client is gone; a client that sends more than is kept is disconnected (`server/waiting.rs`). The app asks again every second for the sessions that are left | `server/tests/joins.rs`; with the real `ferrumd` and 40 sessions `every_session_ends_when_all_are_closed_at_once`, and `sessions_closed_during_an_import_end`; `app/projects/tests/joins.rs` |
| J3 | The running dot woke a hidden window that has the keyboard | it rests until the window is seen | `a_hidden_window_arms_no_timer_for_the_running_dot` |
| J4 | The notice about closing without the daemon was never painted | a notice is shown over *Reconnecting...* | `window/joins_tests.rs` |
| J5 | *Close session* without the daemon only moved the focus | it does nothing then | `app/projects/tests/joins.rs` |
| J6 | The notice of kept sessions replaced that of an update | it waits until nothing else is told | the same |
| J7 | A restarted session was taken for the new one of a split | only a session that was not there is new | the same |
| J8 | A change of the titlebar lost the rail, the pass-through mode, the notice and the search | the new window takes them over | `window/joins_tests.rs` |
| J9, J10 | The guide, this file and Q-30 did not tell what the code does | corrected; Q-30 has the constants of WP-18 | Q-30 and the wake-up table were read against the code |

The verification of these fixes ran the real `ferrum` and `ferrumd` together and found five more defects in the new code
(N1 to N5, fixed on branch `joins-fix2`, on `int-20`). Each fix has a test that fails without it.

| | Defect | Now | Covered by |
|---|---|---|---|
| N1 | *End sessions* during an import, or with a *New session* that waits, left programs running: the window saw no session and went before the daemon started them | Protocol 1.9 adds `EndSessions` (`server/ending.rs`): what its client asked for before is done and ends too, an import starts nothing, and the window goes with the answer, which comes after all that. It holds also for a window that does not wait (*Quit* in the Dock, a logout, a second *Close*). What was imported stays listed with its history, and starts when a window connects or opens a project | `server/tests/ending.rs`; the real daemon: `an_import_starts_nothing_after_the_end_of_all_and_is_there_later`; `the_window_goes_when_the_daemon_says_that_all_ended`, `an_app_that_the_system_ends_does_what_closing_does` |
| N2 | A *Remove project* that waited deleted the project an import with *Replace* had just brought back | what waits about a project or session is forgotten then and answered with what is there; a new project is still made | `what_waited_is_not_done_to_a_project_that_an_import_replaced` |
| N3 | A layout that waited was refused when one of its panes closed meanwhile | it is stored without that pane | `a_layout_that_waited_keeps_what_did_not_close` |
| N4 | A recipe over 64 KiB that had to wait cost the connection; a process that reconnected took the room of all | a change is kept whatever its size until the bound is reached; what gone clients left has a room of its own | `a_large_recipe_waits_for_an_import`, `a_client_that_reconnects_costs_no_other_its_changes` |
| N5 | The table of wake-ups was here twice | once | by reading |

The real `ferrum` and `ferrumd`, debug build, macOS, 2026-12-24, with the verifier's driver (a window
closes with *Never* while a test client imports 10 sessions; imports of 57 to 154 ms). No program was left in any run:

| Run | Result |
|---|---|
| The window closes during the import, 6 runs | none of the 10 started, the daemon ended after its second of grace where no other client came (2 of 2), and the next daemon had all 10 |
| *New session*, then it closes during the import, 3 runs | the new session ended, then the window went |
| The same with the 10 sessions, and it goes without waiting (closed twice), 3 runs | the new session ended, the next daemon had the 10 |
| *End sessions* with 40 sessions, 1 run | 40 of 40 closed in 81 ms, window and daemon ended |
| This window with the `ferrumd` of `int-20`, 5 runs of the first two and the last | none left; but the 10 had started, so they were closed and are not listed later |

PROVISIONAL (the spec does not say):
- 4 000 changes or 512 KiB that wait a client, one frame over that at most, then it is disconnected; it connects again and
  is told what is true. All that are gone share as much again, the smaller queues first.
- Closing a session is not under the rate limit: each ends once, so the sessions there are bound it.
- The app asks again every second while it ends the sessions, without an end. A daemon before protocol 1.9 cannot say that
  nothing starts any more: the window goes after one second without a session, also when there was none.
- *End sessions* ends also what another client starts until it is answered.

Open items / not verified:
- With a daemon from before this change, *Close all sessions* of a project with more than 32 leaves the rest, listed as
  running; only leaving the app asks again. There an import that takes over a second to start a session, and a window that
  the system ends, can still leave programs running; the next start tells of them. The imported sessions it did start are
  closed like all others, so their projects list none.
- Imported sessions that *End sessions* held back start for any client that connects while the daemon still runs.
- After *Quit* in the Dock during an import, the next start can tell that sessions were kept, though they are only the
  imported ones that start then.
- What waits is in memory: a daemon that is killed forgets it, as it does what was not written yet.
- The question about a daemon that was refused still covers a notice.
- *Quit* in the Dock and a logout were not tried with the real app, only a window that goes without waiting. An update
  has no such case: it is put in place by the next start, before any window. Nothing ran on Linux or Windows.

## WP-19 Documentation (branch `wp19-final`, on `int-11`)

- User guide in `docs/user/` (install, quick start, projects, terminal, shortcuts, settings, themes, moving,
  FAQ, compatibility), README with pictures, CONTRIBUTING, CHANGELOG. Its statements were compared with the code of
  `int-11`: ended sessions, updates and packages, the menu bar, several windows, progress and command marks,
  `xterm-ferrum`.
- `ferrum-ui` `tests/user_docs.rs` compares the tables of shortcuts, settings (defaults and bounds) and
  built-in themes with the code, and reads the example files of the pages.
- The pictures in `docs/images/` are of the real app on macOS (2026-12-24, debug build, scale 2, invented
  project); the memory they show is not a measurement. How to take them again: `docs/manual-verification.md`.

Open items / not verified:
- Nothing of the guide was tried by a person on Linux or Windows: MV-19-1 to MV-19-3. What it says of them
  comes from the code.
- What `install.md` says of the packages and of an update comes from the code and from the WP-18 section below;
  no package was built for it.

Found in the code while writing, still open:
- `docs/09` §6 and §7 give *Quick switch* `Ctrl+Shift+O`, which no command has in the code (`Ctrl+P` switches).
- Seen while taking the pictures, not measured or explained: with the same script, window (2560 x 1520 pixels) and
  debug build, the status bar said 39 MB on `int-2` and 55 MB on `int-11`, then 83 to 86 MB after a session ended
  and was restarted. One picture of that window is 15.6 MB.

## Gates that were missing (branch `gates`, on tag `int-19`)

Built: `xtask startup`, `xtask idle`, the window's half of `xtask flood`, `memcheck --quick`. All in the `memcheck` job of CI on the
three OS. Results on the maintainer's Mac (Apple M2, release). **None of them has run on Linux or Windows yet.** The column *Now*
was measured **on battery**, at a load of 2 to 5; the runs before it on mains power, unless it says otherwise.

| Gate | Limit | Before | Now |
|---|---|---|---|
| `AC-PERF-05` warm, first frame, slowest of 10 | 120 ms | 140 to 162 ms | 103 to 107 ms on mains power, 113 and 139 on battery (**failed**): to be measured again |
| `AC-PERF-05` cold, first frame with the session, slowest of 10 | 250 ms | 168 to 191 ms | 173 and 174 ms (median 164) |
| `AC-PERF-04` window that shows the flood, 20 sessions | 60 fps | 55 to 56, **failed** | 60.00 in 3 of 12 runs, 50.6 to 59.8 in the others: **not met**, see below |
| `docs/03` §4, wheel through 10 000 lines, slowest frame | 4 ms | 29.7 ms at scale 2 (p50 5.15, p99 21.88) | 5.47 ms at scale 1 (p50 1.26, p99 3.76; 8 of 3 334 over): **not met** |
| `AC-PERF-06` wake-ups and CPU in 30 s, window in view | 0 and 0.0 % | not measured | 0 and 0.00 %, window and daemon |
| `AC-PERF-06` the same without the keyboard, and the daemon without a window | 0 and 0.0 % | not measured | 0 and 0.00 % |
| `AC-PERF-06` the same, minimized | 0 and 0.0 % | not measured | 0 and 0.00 % in one run; the run before **failed**: 1 to 5 wake-ups in most 5 s for 240 s |
| `AC-PERF-01` latency (existed) | p99 10 ms | p50 0.17, p99 2.18 ms | p50 0.53, p99 6.99 ms |

Causes fixed:

- Launch: on macOS the menu bar was made before the first frame, and `winit` made its own first. It is now made right after the frame.
  Of the time, about 30 ms make the application object, 12 end its launch and 30 make the window, all inside AppKit; Ferrum's own part
  is 1 ms before and 5 ms of paint.
- **Taken back: 91 and 93 ms for that launch.** On macOS the frame was painted together with the window, still inside the launch, and
  counted there. The system can send a frame to the screen only when the launch has ended, so at least part of the 20 ms gained was the
  clock and not the screen. It was also a difference between systems that the spec does not have. The frame is painted when the
  system asks for it again, on all three.
- Frame rate: the daemon counted each interval from when the frame went out, so every late turn put all the later frames off. It
  counts from when the frame was due; and the interval was 16 667 µs, which is below 60 a second, now 16 666.

Choices where the spec is open (PROVISIONAL):

- Startup: cold means that `ferrumd` does not run, as `NFR-PERF-05` says; the system's file cache is left alone and is warm in both.
  The spec gives no percentile: the slowest launch decides. Cold is held to the frame *with the restored session*, the stricter
  reading. A warm start shows its session at 165 ms (median, 181 at most): printed, without a limit, since the spec asks for the
  first frame. Reading the daemon's messages before the first paint would show it about 70 ms sooner; not done.
- Idle: 30 s in a row without one context switch of any thread, found within 240 s (120 s within 360 s for the window
  in view), because after a start or a change of focus macOS itself wakes any window for one to two minutes. A bare `winit` window
  (`window_floor`) does the same, with 0 to 14 switches each 5 s, and rests later. The minimized window did not rest in one run.
  Then this build and `int-22` were watched side by side: both woke in the same seconds, and both rested from the 60th on. What the gate therefore cannot see: a timer slower than 120 s with the window in view, or than 30 s in the other
  states. In view the cursor's blink is off, as `NFR-PERF-06` excepts it; a window without the keyboard, whose cursor would blink
  with it, is a state of its own. A state that was not reached fails. On Linux that needs a window manager, so CI starts `openbox`
  (not run yet).
- Bursts of about 150 switches in the window about every 10 s, seen once: each was a `Focused` event (the keyboard went to another
  app and back) and the two repaints it needs, not a timer. The person at the computer or macOS moved it.
- Frame rate: a frame counts when the pane shows another text. The rate is the slope of the line nearest to the times of 601 frames,
  and the median of three such parts decides; so one bad part of 10 s may hide, and the longest wait is printed only. Before, 600
  frames were divided by 599 intervals, so the 60.09 recorded here was 59.99. The daemon paces 60.002, so there is no margin.
- Two frames of a session: each interval has one at most, and half an interval lies between any two. A whole interval between any two
  and 60 a second cannot both hold when a turn of the loop is late.
- On hosted runners (`--against`, `docs/08` §8) startup is held to +10 % against the base, and the *median* to twice the limits, while
  the local gate holds the slowest. The window has to show 60 where the base does, else at most 10 % fewer than it and at least 30.
- Scrolling: a frame is timed from the notch to the frame with all its rows, so the daemon's answer is in it. The notches come 17 ms
  after the frame before, since the daemon joins faster ones, and the first 500 ms after the last output, whose frame the daemon would
  make it wait for. The window has 1440×900 real pixels. In CI (`--against`) its p50 and p99 are
  compared with the base in 3 pairs of runs, as the latency's are, and every frame is held to 8 ms. That comparison has not run yet.
- Sizes: `xtask dist sizes --against` builds both and compares the three programs as a whole, in the packaging job of pull requests.
  Where `cargo bloat` is installed (in CI on Linux) it also prints the ten largest crates in the code of `ferrum` and `ferrumd` and how
  they changed, without a limit; 0.12.1 leaves about 46 KB of `ferrumd` without a crate. The label is read from the event, so after adding `size-ok` the job has to start from a new push or
  from closing and opening the pull request. **The label does not exist on GitHub yet.**
- `UI-BASE` of `memcheck`: `before_window` is read on another thread while macOS makes the menu, so it moves between runs. No limit.

**Frame rate (`Q-57`) and scrolling (`Q-58`).** Both were open here. The causes and the numbers on mains power are in *Scrolling, the flood and the
stall* above.

**To be measured again on mains power**, on a quiet computer; these numbers were taken on battery and are not final:

- `AC-PERF-01`: p50 went from 0.17 to 0.53 and p99 from 2.18 to 6.99 ms, both within the limit. The cause is not known. Battery is likely
  (other runs on it gave a p99 of 1.8 and 7.4 in turn for one program), but `latency --against int-22` was not run.
- `AC-PERF-05`, both rows: the cold one was measured with that frame too. `AC-PERF-04`, the 60 frames a second. The 4 ms of the scrolling.

One `memcheck` of nine failed at `gates-r1`. The cause is still unknown.

Every other command and line, compared with what exists:

- `memcheck --ci` and its JSON file are only in the example workflow of the spec; the job in `ci.yml` replaces it and saves no file.
  `xtask graph` is only the name of a row in `docs/07`: `check-deps` does it. `bench --quick` existed.
- Measured in no CI job: `memcheck --hidpi` (`AC-MEM-04`, needs a dense display) and one hour of fuzzing per target on the release
  commit (`AC-TERM-03`; nightly runs 10 minutes). With `vttest` and the applications of `docs/08` §6 they are now rows MV-GATE-1, 3, 4 and 5
  of `docs/manual-verification.md`.
- Covered in part: the absolute targets of `AC-PERF-02` and `AC-PERF-03` (the benches are compared with a baseline and twice the
  target).
- `docs/03` §4, `cat` of 100 MB beside Alacritty 0.17.0, built from its source: `xtask alacritty`, median of 5 each, **1.00** (goal 1.5,
  informational, not a gate): 1.09 to 1.13 s for Ferrum and 1.09 to 1.12 s for Alacritty, on battery. In no CI job; MV-GATE-8.

## Idle memory and returned memory (branch `memory-2`, on tag `int-17`)

`docs/08` §5 names `memcheck --idle` (`AC-MEM-02`) and `memcheck --release` (`AC-MEM-03`), and neither existed. Both do now, with the
spec's numbers, in the CI job on the three OS. Results on the maintainer's Mac (Apple M2), release, `phys_footprint`, scale 1:

| Gate | Limit | Measured | Result |
|---|---|---|---|
| `AC-MEM-02` daemon, one empty session | below 8 MB | 3.36 to 3.39 MB, 6 runs; 3.11 MB with the median rule below | passes |
| `AC-MEM-02` window, one empty session | below 22 MB | 25.79, 23.41, 23.12, 22.89, 23.28, 23.46 MB; 23.20 MB with the median rule | **failed**; now 18.6, see *The empty window below its limit* |
| `AC-MEM-03` returned within 10 s | 70 % at least | before 2 and 6 %; now 87, 91, 86 and 91 %; 91 and 86 % in the hard case below | passes, it failed before |

Each number is now the median of 5 s of samples for each process: one sample could be off by a buffer of the window (5.19 MB) while
the cursor blinks. A run at another scale than its mode asks for, or whose window is covered after the measurement, fails.

`AC-MEM-03`: the limit of one release in 30 s also held for closed sessions, so their memory waited. On macOS and Windows it goes
back 1 s after the first one closes, at the next moment the daemon's loop would sleep, also between two frames of a session that
prints. With 20 loaded sessions, one of them flooding, ten closed ones each came back 1.0 s later; a release took 0.04 to 0.09 ms,
and the echo's p99 stayed at 0.4 ms (release build, one run).

`AC-MEM-03` on Linux (`Q-56` of `docs/14`) passes too: *Memory of the daemon on Linux*, next.

`AC-MEM-02` on macOS (`Q-55` of `docs/14`): **the gate passes with ADR 0031**, accepted by the maintainer on 2026-12-25 (*The empty window below its limit*,
above). What follows was measured before it.

**The limit is below what an empty active window costs (23.9 MB). Behind another app that window is just under
it (21.6 MB), and Ferrum, 1.3 to 1.9 MB more, is over it.** The title of commit
a93a2f9f leaves the word *active* out.
`crates/ferrum-app/examples/window_floor.rs` opens the same `winit` window with a `muda` menu and nothing of Ferrum, and paints
nothing. MB, 3 runs each, 1440×900 at scale 1:

| | Active window | Behind another app |
|---|---|---|
| Floor without a surface | 18.81, 18.53, 18.71 | 16.42, 16.40, 16.22 |
| One buffer of the window (5.19 MB) added | **23.9** | **21.6** |
| Ferrum | 25.79 | 22.89 to 23.46 |

The gate prints whether the window has the keyboard, which explains the two levels. The run of 25.79 was before it did; that its
window was active is inferred from other runs at 25 to 26 MB whose cursor blinked, which only an active window's does. A window that
another one covers gives its surface back and measured 18.1 MB, under the limit: the gate now refuses such a run.

What Ferrum adds behind another app, KB: its heap 1280 (about 500 in use, the rest kept by `mimalloc`), data of its program 240,
stacks 80, page table 64. Nothing in it reaches 22 MB: without any of it an active window is still at 23.9. Options:

- a limit for macOS that excludes the window's surface, as `AC-MEM-04` does (Ferrum: 20.6 active, 18.1 behind), or one above the floor;
- the system's allocator in the window process: at most 0.8 MB, against ADR 0016, and not enough alone;
- a window without the native titlebar: about 5.4 MB in a bare AppKit program, against `docs/11` §4.1 (native traffic lights).

## Memory of the daemon on Linux (branch `linux-memory`, on `stack` b399a5f3)

Two gates failed on Linux: `AC-MEM-03` always (17 to 34 % returned in 5 runs, 70 % asked) and the soak, `AC-MEM-05`, now and then. All numbers are
from GitHub's `ubuntu-latest` (x86-64, PSS). Limits, duration, warm-up, workload and seed are unchanged.

What changed:

1. A reflow frees the buffers it grew (`2f9ff394`, already on `stack`).
2. The cells of a screen are one block (ADR 0032, `docs/02` §3.1, maintainer decision 2026-12-25).
3. `ferrumd` sets glibc's `M_MMAP_THRESHOLD` to 32 768 (ADR 0016). 65 536 failed `AC-MEM-03` in two of three runs with the block.
4. The soak takes a sample every 10 s, not every minute: the window's surface has a random size, which moved the slope by up to 0.4 MB/h.
5. The soak sends a command and its title as one input. A key of the UI between them made it wait for a title nobody set: 14 of 111
   short runs on `stack` (51828047054), one of six of an hour (51819171364), none of 214 since (51833868422). The daemon was idle and
   answered the next line: the test was wrong, not the daemon. Those runs were
   made on b399a5f3, where a session the UI had asked for took the keyboard from the one chosen after it. That is fixed (*What the logs of
   the soak showed*), so a key can no longer get there; one input stays.
6. The soak fails when a command did nothing, and when it measured for less than 24 minutes after the warm-up (branch `memory-last`,
   after the runs below, which all measured for 50 minutes or more). The window's surface alone gives the slope a standard error of
   0.4 MB/h then, 4.6 after 5 minutes and 0.15 after 50, by calculation for Linux. **On a Mac with a Retina display it is about 3 MB/h
   even after 50 minutes**: the surface is far larger there. A run of 7 minutes on the M2 did all its commands and 40 rounds in view, went up
   and down between 32 and 86 MB and failed the limit; it says nothing of a growth. The soak of the gate runs on Linux.

| Gate | Before | After |
|---|---|---|
| `AC-MEM-03`, returned | 17 % (51802941363), 33, 34, 32, 25 % (51808512039, 51813734816) | 88, 90, 90 % (51815518203), 87 % with the final code (51827967588) |
| Daemon in the reference scenario (18 MB allowed) | 9.89 to 9.95 MB | 10.09 to 10.14 MB, **about 0.2 MB more**; 9.98 MB in the run with the final code |
| Both programs in it | 21.19 to 21.36 MB | 21.32 to 21.39 MB; 21.28 MB |
| Idle daemon | 3.45 to 3.49 MB | 3.43 to 3.51 MB; 3.29 MB |
| `ferrumd`, bytes (3 000 000 allowed) | about 2 944 600 | 2 945 688 (51846594712) |

The soak, slope after 10 minutes of warm-up, limit 1 MB/h:

| Runs of 60 minutes | The test, MB/h | Daemon's anonymous memory, KiB/h |
|---|---|---|
| Before (51315091760) | 0.51, 0.39, **1.33 failed** | 444, 390, 730 |
| With change 1 (51316379908) | 0.85, **1.18 failed**, 0.97 | 555, 1 004, 681 |
| With 1 to 4 (51819171364) | 0.51, 0.26, 0.34 | 199, 129, 242 |
| The same at 16 384 (51819171364) | 0.26, 0.30, **one failed by the wait of change 5** | 97, 156 |
| Final code (51839124097) | 0.41, 0.40, 0.13, 0.51 | 204, 271, 28, 212 |
| Final code with a leak of 1 MB/h | **1.63 failed, as it must** (51846545831) | 1 373 |

A run of 180 minutes with the final code passed with -0.08 MB/h (warm-up 30 minutes, 51839124097). By hour, the first from minute 10,
both programs had 0.36, 0.09 and -0.01 MB/h: the daemon fills in the first hour and then stays.

A first run with a leak passed with 0.56 MB/h (51839124097), because there was none: the compiler removes an allocation that is only
forgotten. A first search for the wait of change 5 (51822371515) ran no soak at all, as its code did not compile; it does not count.

The cost, against the code before both changes: `ascii_8mib` 7.1 % slower, the other parse benches from 2.1 % faster to 1.7 % slower,
reflow 2.6 % faster (medians of 4 in turns, 51846594712). The echo beside a flood 1.2 % slower at p50, a key to its frame 22 % faster at
p50 and 1.7 % slower at p99, scrolling the same at p50 and 2.3 % slower at p99, the window at 60 frames a second (51827967588).

Some of these soaks logged in the window `a row from the daemon did not decode`, with `row cells take more than the 50 columns of
the row`: a defect of the daemon, fixed since (*What the logs of the soak showed*).

## Memory of the two processes (branch `memory`, on tag `int-12`)

Reference scenario on the maintainer's Mac (Apple M2), release builds, `phys_footprint` in decimal MB, median of 3 paired runs,
old and new in turn:

| Window | UI | Daemon | Together | Without the surface |
|---|---|---|---|---|
| 1440×900 pixels (scale 1) | 27.17, now 26.84 | 12.60, now 11.39 | **39.73, now 38.19** | 34.5, now 33.0 |
| 2880×1800 pixels (scale 2) | 43.29, now 42.70 | 12.39, now 11.44 | **55.67, now 54.13** | 34.9, now 33.4 |

At scale 2 the total is above 50 MB: one buffer of the window is 20.7 MB. The gate there is `AC-MEM-04` (below 42 MB without
the surface). `cargo xtask memcheck` now runs the scenario on a Mac at scale 1 (an app bundle without Retina resolution) and
`cargo xtask memcheck --hidpi` at the display's scale; both print the scale and both numbers.

What was changed: freed memory goes back once, 1 s after the last large work and at most every 30 s, in both processes
(`ReleaseTimer`; work that goes on puts it off for 30 s at most). Before, the
daemon's only release was at its start, before the sessions were filled, and the window had none. With it the daemon frees the
spare chunk buffers and the unused input buffers. A reflow frees what it grew (from `fix/soak-growth`).

Owners, KB (`footprint -v`, one run):

| Window process | 1x before | 1x now | 2x before | 2x now |
|---|---|---|---|---|
| Window surface | 5072 | 5072 | 20480 | 20480 |
| AppKit's heap (Malloc Small, Tiny, metadata) | 10672 | 10800 | 10576 | 10768 |
| Data of the system's libraries | 4671 | 4671 | 4527 | 4527 |
| Ferrum's heap (mimalloc, shown as IOAccelerator) | 3264 | 2512 | 3168 | 2512 |
| CoreUI images | 416 | 416 | 1120 | 1120 |
| Page table, stacks, the rest | 2513 | 2449 | 2305 | 2369 |

| Daemon | before | now |
|---|---|---|
| Ferrum's heap (mimalloc) | 10240 to 11264 | 9648 to 9952 |
| Everything else | 1488 | 1488 |

- Not kept after use, measured at scale 2 in release: settings opened and closed, zoom, resizes, 200 000 lines, three restarts of
  an ended session. All stay at 40 to 42 MB, plus one buffer (20.7 MB) for 15 to 40 % of the time while the cursor blinks.
- `window_created` in the `UI-BASE` line varies from 15 to 36 MB: the first frame is painted while that sample is taken. The
  window costs about 4 MB, and the rest is its first buffer.
- A minimized window keeps its buffer charged: the system holds the last frame although Ferrum released it.
- Speed, old and new binaries in ABBA order, 6 runs each, median: push +0.2 %, seal +0.4 %, parse ASCII -0.1 %, parse SGR +1.3 %,
  reflow 0.0 %; the read bench, whose code did not change, +2.0 %. Flood: the echo and the throughput are equal within the noise.
- `AC-MEM-02` was not measured by any gate; see the section above.

## Release size (branch `size-final`, on tag `int-10`)

Both programs are under `NFR-SIZE-01` on macOS arm64 and, linked on the maintainer's Mac, on Linux x86_64. **Windows and Linux
arm64 are not measured on this tree**; `cargo xtask dist` checks both limits on every program that is packed, in CI and in the
release. The sizes in the sections of the packages below are older.

Stripped bytes after each commit, `ferrumd` (limit 3 000 000) and `ferrum` (limit 6 000 000):

| Commit | macOS arm64 `ferrumd` | `ferrum` | Linux x86_64 `ferrumd` | `ferrum` |
|---|---|---|---|---|
| `int-10` | 3 439 104 | 6 362 816 | 4 066 816 | 8 909 200 |
| `perf(render)`: repaint loops for a binary built for size | 3 439 104 | 6 329 776 | 4 066 816 | 8 866 896 |
| `perf(config)`: own decoder (`decode.rs`) | 2 843 904 | 5 817 328 | 3 298 560 | 8 205 984 |
| `build`: release at `opt-level = "s"` outside the hot crates | 2 614 048 | 4 567 760 | 2 959 240 | 6 186 312 |
| `perf(config)`: archive names without the compatibility tables | 2 614 048 | 4 501 680 | 2 959 240 | 6 121 176 |
| `build`: zstd without the compressors above level 3 | 2 614 048 | 4 484 944 | 2 959 240 | 6 087 256 |
| `refactor(app)`: answers of the helpers as structures | 2 614 048 | 4 451 840 | 2 959 240 | 6 051 160 |
| `perf(config)`: own encoder (`encode.rs`) | 2 614 064 | 4 418 736 | 2 962 272 | 6 012 568 |
| `refactor(ui)`: hits kept in order, not sorted | 2 614 064 | 4 402 192 | 2 962 272 | 5 999 768 |
| `build`: `skrifa` and `toml` at `"z"` | 2 597 968 | 4 321 104 | 2 961 848 | 5 979 720 |
| `perf(render)`: shaped runs of a full screen kept | 2 597 968 | 4 321 104 | 2 961 848 | 5 979 784 |
| `build`: paths of the crates without their folder | 2 581 456 | 4 288 080 | 2 953 144 | 5 954 568 |
| `refactor(config)`: tables and themes without a sort | 2 581 440 | 4 271 520 | 2 944 736 | 5 935 896 |

`ferrum-update`, which has no limit: 2 146 896 to 1 800 752 (macOS), 2 600 016 to 2 125 088 (Linux). The Linux programs are
linked with `rust-lld` against the libraries of Debian 12; an earlier tree built this way differed by less than 0.1 % from the
runner's.

What it costs. Apple M2, a busy computer, `int-10` and this branch in turns, 3 rounds, change of the best median. The
branch was then at its `skrifa` commit; the ligatures were measured again after theirs:

| Bench | Change |
|---|---|
| `vt_parse`, seven cases | -6.0 % to +4.5 % (`sgr_heavy_8mib`, the largest) |
| `vt_reflow`, `proto_encode`, `daemon_search`, `scrollback_*` | -6.5 % to +2.1 % |
| `render_repaint` `typical`, `dense`, `dense_2x` | +3.6 %, +1.9 %, +8.0 % (medians of the pairs: -2.8 %, -1.5 %, +1.3 %) |
| `render_repaint/damage_4_rows` | +4.8 %, and -1.4 % when repeated with 5 rounds |
| `render_repaint/dense_ligatures_200x60` | +14 % at first, over the 10 % of the gate; with the runs kept 1.06 ms instead of 1.72 ms. **Only in a new window**: after scrolling it was slower than before, see below |
| First paint of a dense screen, each glyph rasterized once (scratch program) | about 200 µs; 184 µs with the font crates at level 3 |

On the tree without WP-12 to WP-18, before and after the profile: on the Linux x86_64 runner the reference memory was 22.63 /
22.52 / 22.69 MB and 20.99 / 21.32 / 21.25 MB, the latency ratios (6 pairs) 0.996 at p50 and 1.021 at p99, the flood p50
ratio (16 pairs) 1.041. The largest slowdowns inside the programs were 4.7 % (Unicode) and 3.8 % (SGR). **On this tree memory,
latency and flood are not measured.** zstd has its feature `thin`: 240 / 723 MB/s instead of 300 / 1 238.

Only the builds of `cargo xtask` leave the folder of the crates out of the paths; a plain `cargo build --release` is larger by
the difference of that row.

### After the verification (branch `size-fix`, on tag `int-19`)

Stripped bytes. The macOS programs are those of `cargo xtask dist`; no such build of `int-19` was measured:

| Commit | Linux x86_64 `ferrumd` | `ferrum` | macOS arm64 `ferrumd` | `ferrum` |
|---|---|---|---|---|
| `int-19` | 2 957 920 | 5 976 416 | | |
| `refactor(config)`: paths in order without a sort | 2 959 696 | 5 966 880 | 2 562 480 | 4 282 464 |
| `perf(config)`: settings read into their defaults (`fields.rs`) | 2 941 536 | 5 948 640 | 2 562 640 | 4 282 640 |

- `ferrum` has 51 360 bytes left on Linux x86_64. The aim of 150 KB is not reached.
- Full repaint of the dense screen with ligatures, `int-19` and this branch in turns, 3 rounds, load 4 to 7: after 50 other screens
  5.33 to 5.67 ms before and 0.99 to 1.02 ms now; in a new window 1.00 to 1.87 ms and 0.99 to 1.07 ms. `dense_200x60`, without
  ligatures, 0.76 to 0.81 ms in both.
- Tried on Linux x86_64 and not kept, change of `ferrum`: `--icf=safe` -2 656 bytes; zstd, tar, fontdb, softbuffer, rfd,
  tracing-subscriber and postcard at `"z"` +2 736; read-fonts, font-types, tiny-skia-path and bytemuck at 2 +17 888; one copy of the
  decoder's `next_value` for each type +10 992.
- For the maintainer, not applied: `panic = "abort"` for `ferrum` alone, 474 048 bytes less (measured on `int-19`; the profile of the
  spec's template says `unwind`, and the two programs would need a build each); the border of a chrome tile as a filled ring, not a
  stroke, 61 408 bytes less (branch `size-ring`), which moves 64 pixels of the golden image `chrome_tiles` by at most 8 of 255.

### Windows (branch `size-win`, on `stack` at 0ba18e7f)

CI measured 3 077 632 bytes for `ferrumd` on Windows x86_64 (run 51802941363). It is linked here with `lld-link` and without the
C runtime, so the column of Windows compares trees with each other and is not the size of a release:

| Tree | Windows x86_64 `ferrumd`, no C runtime | Linux x86_64 `ferrumd` | `ferrum` |
|---|---|---|---|
| 0ba18e7f | 2 967 552 | 2 996 624 | 5 954 784 |
| Project files read in `ferrum-project`, one copy of `Client::send` | 2 946 560 | 2 979 728 | 5 955 024 |
| Two short lists as vectors, names in order without a sort | 2 906 624 | 2 944 600 | 5 955 024 |
| `day25-size`: project files read in `ferrum-daemon` again (`docs/04` §2), on `stack` at b399a5f3 | 2 910 208 | 2 949 784 | 5 955 616 |

- **The release on Windows x86_64, measured on CI** (run 51821805890, on the tree of the row before the last, without the later commits of `stack`):
  `ferrumd` 2 939 904 bytes and `ferrum` 4 766 208. The Universal CRT now comes from Windows, not from each program; both start once
  installed.
- Speed, Apple M2, a busy computer, 0ba18e7f and this branch in turns, 4 rounds, change of the medians:
  `proto_encode` -0.5 % and -0.1 %, `daemon_search` -2.6 % and -1.9 %, parsing in the daemon -3.3 % to +0.3 %, the frames a client gets
  (bench `daemon_frame` of `size-daemon-s`) +0.1 % to +0.2 %.
- Tried and not kept: one function that writes every field of a message, 13 312 bytes less, but `proto_encode/damage_200x60` 27 % slower;
  a lower limit for inlining (`-inlinehint-threshold` 225 and 100), 27 136 and 48 128 bytes less, but sealing a block 12 % to 15 %
  slower; `ferrum-daemon` at `"s"`, ASCII parsing in it 22 % to 55 % slower.
- The compiler vectorizes the loops of a whole program by the level of the crate that is linked: `ferrumd` at `"s"` loses it also in
  `ferrum-vt`, which is at 3.
- For the maintainer, not applied: the `main` of `ferrumd` in a package of its own at 2 and the rest of `ferrum-daemon` at `"s"`, 225 792
  bytes less than 0ba18e7f on Windows (branch `size-daemon-s`, which has no such package yet; measured by linking it at 2). Frames up to
  18 % and history rows 34 % faster; ASCII parsing 4 % to 10 % and one kind of regular expression 12 % slower. Its row encoder makes
  `proto_encode/row_200_cols` 34 % slower, to be solved first.

## WP-17 Hardening, code part (branch `wp17-fix`, on tag `int-4`)

What was found there and is fixed since: the pass-through mode without a sign and the stale cursor (WP-17 section), and
the cause that *Check now* gives without `ferrum-update` or without a release (WP-18 section).

## WP-17 Hardening, code part (branch `wp17-fix3`, on tag `int-10`)

Memory, allocator, start, size, latency, the 1-hour fuzz runs and the soak are the next phase and were **not measured**
here; WP-17 is not finished.

What was there and what was missing:

| Item of `docs/12` | Was there | Was missing, now done |
|---|---|---|
| Panic isolation (`NFR-REL-01`, `docs/02` §10) | `session.rs` `guarded` around the terminal state; `server/lifecycle.rs` `fail_session`; five kinds of worker jobs. No test injected a panic | one design (`server/isolation.rs`): work about a session, a pass over all of them, a step of the loop, and the cleanup of a session step by step; a request and a connection (`server/clients.rs`); every worker job (`worker.rs`). A dropped `PtyChild` ends its program. `server/tests/isolation/`: a panic in each port |
| `kill -9` (`NFR-REL-02`, `FR-SESS-001`, `FR-SESS-008`) | `tests/sessions.rs`, one kill each; stale lock, socket and spill cleaned at the start; the UI reconnects and says so | five kills in a row of the daemon, the UI and both, with a check of what is left: `tests/kills.rs`; the real `ferrum`: `tests/ui_kills.rs`, in `cargo xtask memcheck` |
| Fuzz (`docs/08` §2) | `parse`, `decode`, `decode_chunk`, `load`, `theme` | `payload` (OSC, kitty, sixel, iTerm2), also in the nightly workflow; the corpora of `ferrum-config` and `ferrum-scrollback` run in the ordinary tests as those of `ferrum-vt` and `ferrum-proto` did |
| Idle wake-ups (`NFR-PERF-06`) | no periodic timer | the audit below; two defects |

Defects found; each test fails without its fix:

| | Defect | Fix and test |
|---|---|---|
| D1 | A panic in a session's PTY or start, or over a request, ended the daemon with all sessions | `a_panic_in_one_session_fails_it_and_the_rest_goes_on`, `a_panic_while_a_session_starts_leaves_the_others`, `a_panic_over_a_request_ends_that_client_only` |
| D2 | A panic while a session closed (or a file was written or a chunk sealed) ended the worker: no history sealed or project saved after it | `a_session_is_closed_whatever_panics`, `a_job_that_panicked_still_answers` |
| D3 | A daemon killed during a write left its `.tmp` file in the data directory for ever | `ferrum-config` `store::remove_unfinished`, called by `projects.rs` `load`: the names of the writer itself, for projects and their order only, under the instance lock that keeps other daemons out (`a_start_removes_the_half_written_files_of_a_killed_daemon_only`); `a_daemon_killed_again_and_again_starts_clean_and_restores_its_sessions` kills it in the middle of real writes |
| D4 | With the worker's queue full, the loop turned without sleeping until there was room | the worker wakes it (`worker.rs` `tell_room`); `a_full_worker_does_not_keep_the_loop_awake` |
| D5 | The cursor's blink timer kept waking a hidden window that has the keyboard | `ferrum-app` `app/handler.rs` `next_blink`; `an_unfocused_idle_window_waits_for_events_only` |
| D6 | A panic during the cleanup of a session ended the daemon, or lost the session without telling its clients | the session stays in the map, each step guarded by itself (`server/isolation.rs` `end`); `tests/isolation/cleanup.rs` |
| D7 | A panic while a PTY closed left its program running | `PtyChild` ends it when dropped (`ferrum-pty`); contract test `drop_ends_descendants` |
| D8 | The terminal lent before a failure and a restart came back over the new one | each loan has its token (`server/lend.rs` `is_on_loan`); `the_terminal_of_a_failed_session_does_not_come_back` |
| D9 | A closed child was never reaped: one entry in the process table per closed session, until the daemon ended | the exit watcher wakes the loop when a closed child died and reaps it, without a thread or a timer (`ferrum-pty` `unix/ended.rs`); `closed_children_are_reaped_when_they_die` |
| D10 | An error after the program had started left it running, or a zombie | it starts as the last step of a spawn, in `unix.rs` and `conpty.rs`; `a_spawn_that_fails_leaves_no_program` (Unix) |
| D11 | A panic while the loop read its events left a client that had been congested without the frames it was owed; one in the clips' timer or the memory release was not made up for | each stays marked until it is done; `server/tests/isolation/retrying.rs` |

Every guard of the daemon was removed one at a time, with the worker's answers and wake-ups, the loans, the cleanup of `.tmp`
files, the blink and the reaping: 91 removals (86, and 5 in `ferrum-pty`), and each makes a test fail. Guards around the
terminal and the worker's jobs, which no port can make panic, have the panic put inside them (`src/injected.rs`, tests only).
What only Linux or Windows compiles was not tried: the pidfds of `unix/ended.rs`, `conpty.rs`.

Why each thread wakes up (read in the code, not measured):

| Thread | Wakes for |
|---|---|
| Daemon loop (`server.rs` `deadline`) | events; else only what is pending: next frame, held synchronized output, 5 s handshake, image transfer, idle exit, clip timer, a change over the rate limit (50 ms), an exit status that is not there yet (`EXIT_RETRY`, 1 ms growing to 1 s), a step that panicked (`RETRY`, 1 s), and one memory release 1 s after large work, at most every 30 s (a closed session: 1 s, on Linux with that limit too) |
| `daemon-worker` | a job (blocks in `recv`) |
| Exit watchers, ConPTY driver | the system's event, no timeout |
| UI loop (`ferrum-app` `app/windows.rs` `timers`) | events; else one-shot deadlines while something waits: blink (focused, visible), tooltip, frame retry and release check (at most 120), animation, auto-scroll, search, marks, scrollbar, bell, a new memory figure (100 ms, unless another frame shows it), one memory release 1 s after the last message, key, click or change of a window, at most every 30 s, sessions left to end while the app leaves (1 s). The running dot beats once a second while a command runs, only in a focused and visible window with the animations on |
| UI `ipc` | the socket; reconnection every 10 ms to 2 s only while disconnected; clipboard deadlines only during a transfer; a setting that waits for the lock of its file (every 10 ms, at most 500 ms) |

Fuzz, 2026-12-24, the maintainer's Mac (Apple M2, load 35 to 68, so the runs per second say little), 60 s each, no crash, hang or
leak. The seeds are the repository's fixtures; only inputs that add coverage were kept:

| Target | Runs in 60 s | Corpus before, after |
|---|---|---|
| `parse` | 12 428 | 369, 492 |
| `payload` | 56 536 | none, 241 |
| `decode` | 5 141 210 | 59, 141 |
| `decode_chunk` | 8 376 478 | 4, 157 (from its own run) |
| `load` | 725 034 | 4, 6 |
| `theme` | 435 952 | 7, 36 |

Real window (release, the same Mac): after `kill -9` of the daemon a new one served 50 / 42 / 33 ms later (3 runs) and the
window worked on with the restored session. Both release binaries are **over `NFR-SIZE-01`**: `ferrum`
6 362 800 bytes (limit 6 MB), `ferrumd` 3 439 120 (limit 3 MB; it was 3 241 120, over too, before WP-16). What this work
adds to them was not measured; the size work is in the next phase.

Gate on macOS at `wp17-r3`, on `int-10`: `fmt`, `clippy -D warnings`, doctests, `doc`, `deny` and `machete` pass, and `typos`
on the changed files; the suite passes, 1 832 tests, 29 skipped. `clippy` of `ferrum-pty` and `ferrum-platform` passes for
Windows and Linux, where nothing was run. `ui_kills` passed (new daemon after 36 ms). `check-deps`, `hack` and Rust 1.97 were
not run; no dependency changed.

PROVISIONAL (the spec does not say):
- A panic over a request that is about no session disconnects that client; the UI connects again. One about a session fails it.
- A step of the loop that panicked runs again after at most 1 s (`RETRY`, Q-30). A result of the worker about no session is
  used once: a panic over it loses it, and the log says so.
- A session whose cleanup panicked is shown as failed, also when its program had ended normally.
- A session restarted while its terminal is lent waits for it before it shows new output, so its history stays.
- A session that failed this way reports *internal error*; it stays listed until closed or restarted.

Known limits: a `.tmp` file that a killed *UI* left in the config directory stays until the next write of the same file, which
goes through the same name; on Linux a closed child that cannot be watched, without descriptors left, is reaped
with the next one; a panic in the UI's `ipc` thread is logged and not recovered from; a chunk whose seal panics stays
uncompressed in memory (not measured).

Open: one of the audit's 226 runs that kill the daemon during writes ended with a broken pipe in the test's client, 0.03 s after
the start. Not reproduced and not explained by reading: the daemon closed the connection or ended, and its log was not kept.

Not verified: Windows and Linux (the tests are written for them, CI has not run); the memory cost of the new checks.
Next: the optimization phase (`size-r2`, `fix/soak-growth`), 1-hour fuzz per target, the soak, `AC-MEM-*`, `AC-PERF-*`.

## Gaps of v1.0 against `docs/01` and `docs/09` §12, on WP-16, WP-17 and WP-18

Every Must and Should of `docs/01` and the five cases of `docs/09` §12 were compared with what the user can
reach in the code. The audit of the first round (`gaps-r1`) found 20 defects in it: the rows it showed wrong as met
are corrected here, with what covers them now.

| Requirement | Before | Now, and what covers it |
|---|---|---|
| `FR-SESS-006`, §12 *Session exited* | nothing in the UI could restart; killed looked like exited; at `gaps-r1` most exits were not told on macOS (audit: 3 of 32 were) | the exit is told whichever of the end of the output and the exit is seen first; the whole pane, images and cursor included, is as dim as dim text, nothing in it blinks, and a card below its rows has *Restart* and *Close*; a status that never comes wakes the daemon once a second at most; the new program has the size, history and images of the old one and nothing else it set: `an_exit_seen_after_the_end_of_the_output_is_told`, `an_exit_seen_before_the_end_of_the_output_is_told_and_the_output_read`, `nothing_the_last_program_set_is_left`, `a_program_restarted_during_a_reflow_goes_on_with_the_terminal_that_comes_back`, `the_card_of_a_pane_hidden_by_a_zoom_takes_no_focus`, `the_whole_terminal_is_dimmed`, `a_status_that_does_not_come_wakes_the_daemon_ever_less_often` |
| §12 *Shell fails to start* | an empty pane; at `gaps-r1` the reason was cut in a narrow pane | the whole reason and command, *Edit profile*, *Retry* (protocol 1.8, `StartFailed`): `a_failed_start_has_the_reason_of_the_system_and_its_profile`, `the_whole_reason_and_command_are_shown` (five sizes of pane) |
| §12 *Daemon unreachable* | the sessions went away; at `gaps-r1` old images stayed, a search was lost, the focus moved and some messages went out | they stay, frozen, until the daemon has told its whole state: `every_window_finds_its_project_again_when_the_daemon_restarts`, `the_images_of_the_daemon_before_are_not_taken_for_those_of_the_next`, `a_search_without_an_answer_is_asked_again_after_a_reconnect`, `what_was_asked_while_away_moves_no_focus_after_the_recovery` |
| §12 *Config corrupt*, `docs/02` §10, `FR-UI-005` | set aside in silence; at `gaps-r1` without a path, over the status bar, and not for `window.toml` nor the daemon's settings | a card names each file and its backup, with *Open backup folder* and *Dismiss*; the status bar keeps its items: `every_corrupt_file_is_told_with_its_path_and_backup`, `files_set_aside_are_named_in_every_window_until_dismissed`, `the_status_bar_is_not_its_place` |
| `docs/02` §10 *Spill disabled*, `FR-TERM-011` | told by the daemon, shown nowhere; to nobody when no window was open | the card of files set aside names those sessions too, once, in every window, until *Dismiss*; with no window open the next one is told: `the_next_client_is_told_when_none_was_there`, `a_session_without_history_on_disk_is_named_until_dismissed`, `it_names_the_sessions_without_history_on_disk` |
| `FR-UI-015` *process running* dot | missing; at `gaps-r1` it went on after the exit and woke the app with no dot on screen, at `gaps-r2` also for a dot under a menu or a card, and a step cut the focus ring and painted the cards | it beats at 1 Hz while the shell runs a command and a pixel of a dot can be seen, and a step paints and damages the squares of the dots only (protocol 1.8, `Command`): `no_timer_runs_while_no_dot_is_on_screen`, `a_covered_dot_does_not_beat`, `no_dot_beats_while_the_daemon_is_away`, `a_beat_leaves_the_focus_ring_whole`, `a_beat_paints_no_card`, `an_ended_session_does_not_beat_whatever_its_shell_said_last`, `a_step_paints_the_dot_and_nothing_else` |
| `FR-TERM-009` progress `9;4` | read and never shown; at `gaps-r1` not told to a window that connects later | a chip in percent: `the_progress_is_told_once_and_to_clients_that_come_later`, `the_progress_is_painted_in_percent` |
| `FR-TERM-012` after a reconnect | at `gaps-r1` the image of another daemon was shown | see *Daemon unreachable* |
| `FR-TERM-001` `xterm-ferrum` | no file; at `gaps-r1` it claimed what xterm does | the entry is whole and has only what Ferrum does; its answers, modes and all its keys are compared with the code: `ferrum-vt` `tests/terminfo.rs`, `ferrum-ui` `every_key_of_the_entry_sends_what_it_says`; `tic -x` of ncurses 6.0 (macOS) and 6.6 accept it and give the same |
| `FR-UI-006`, `FR-UI-014` | at `gaps-r1` *Edit profile* was a button only | `edit_profile`, `open_backup_folder` and `dismiss_notice` are commands with keys |

Also corrected: a session is named after its own profile, not the default one; a new session is shown and focused; the
settings no longer stay painted behind *New project*; `Cmd` with a letter that runs nothing no longer types the letter
into the program (`FR-TERM-008`); the help of OSC 52 said that reading always asks; a question about a session ends
with the connection also when another dialog covers it.

Exits with the real `ferrumd` (`ferrum-daemon` `tests/exits.rs`: zsh, bash and sh, 232 exits a run): 6 runs, 1 392
exits, all told, on the maintainer's Mac at a load average of 7.6 to 16. With the old order of the cleanup put back,
that test and three deterministic ones fail.

Found in WP-17 while joining it: after the exit watcher failed, every child was asked once only, so an exit whose
status was not there yet was lost. They are asked again after `RETRY` (`an_exit_the_watcher_lost_is_found_by_asking`).
Also there: a window that went on after its staged update did not start had `SIGPIPE` at its default, so the first
write to a daemon that was gone ended it (`a_closed_socket_is_an_error_after_a_program_that_did_not_start`).

The 33 changes the audit broke the code with were run again, each against the tests of its own crate: all 33 are caught
(28 were not at `gaps-r1`), and so is one more, the text of the card in its panel. One had shown that
`an_image_survives_a_restart_and_a_resize_of_its_session` never restarted anything, which is corrected.
The verification of `gaps-r2` found nine more removals that no test saw; each has one now. They were run again at
`gaps-r3` with 20 of the code of that round: 29 of 29 are caught, one of them only after a test was added for it.

New commands: `restart_session` (`Ctrl+Shift+Enter`, `Cmd+Shift+R`), `edit_profile` (`Ctrl+Shift+F9`, `Cmd+Shift+O`),
`open_backup_folder` (`Ctrl+Shift+F7`, `Cmd+Shift+F7`) and `dismiss_notice` (`Ctrl+Shift+F8`, `Cmd+Shift+F8`). The key
of the first is the program's while one runs, that of the third while no file is told and that of the last while no notice shows. No new settings;
`appearance.dim_text` also sets how dim an ended session is.

PROVISIONAL (maintainer to confirm):

- The keys of the four commands.
- The card of an ended session takes the room it needs below the rows of its pane, so it covers no output. Where the
  pane is too low for the text, the card has the buttons and a panel over the window has the text.
- The running dot has the accent color and changes between its whole and half size; with reduced motion or in a window
  without the keyboard it stands still. Progress without a number shows nothing.
- The card of files set aside is at the bottom right of the panes, 560 px wide, and names up to four files; more are
  counted. An app started later is told again of the ones that the running daemon set aside. The same card names the
  sessions without history on disk, up to four as well.
- An exit that is told before its status can be read is asked for again after 1 ms, then after as long as it has been
  waited for, up to 1 s. After a failure of the exit watcher every program is asked at once and again after 1 s.

Seen in the real app on the maintainer's Mac at `gaps-r1` (debug build, directories of its own,
`FERRUM_TEST_SCRIPT` and its snapshots): both cards, the restart by its keys with the history above, the beating dot,
*42%*, and a new session after `kill -9` of the daemon. The cards were painted into pictures and looked at since. Not
seen in a real window: the frozen panes, the card of files set aside, a click on the buttons, *Edit profile* and *Open
backup folder*; the steps are MV-GAP-1 to MV-GAP-4. Windows and Linux were not compiled, as there were no CI runs. Not
measured: memory, latency, size.

Open: the manual part of `docs/08` §6 (`vttest`, the list of programs) is not recorded (`FR-TERM-020`). *Quick switch*
is `Ctrl+P` on Linux and Windows, as `FR-PROJ-006` says and `docs/09` §7 does not; `Ctrl+Shift+O`, its key there, is
free until the maintainer chooses. The search bar, the chip and the scrollbars of the panes, the menus and the dialogs are
still painted in each frame while they show, as before this work, and a card that lies over one of them with it.

Gates on macOS at `gaps-r3`, load average 4 to 9: `fmt`, `clippy --workspace --all-targets -D warnings`, `cargo doc` with
`-D warnings`, `check-deps`, `typos` and the doctests (10) pass; `cargo nextest run --workspace` without
`real_window`, which opens windows: 1 905 passed, 26 skipped. `cargo deny --offline check` passes with the
advisories on this machine. With `cargo test`,
`large_output_integrity` (PT-18) fails whenever its neighbors run in the same process, whose memory it measures; it
passes alone and with nextest, which gives each test a process and is what the gate runs. Also with `cargo test` only,
`a_change_made_while_the_files_are_taken_is_stored_later_and_in_order` failed in 2 of 17 runs of the app's tests: the lock it
lets go of may be inherited for a moment by a process that another test starts. That cause was not proved.

## WP-16 Platform polish, stacked on several windows

| Item of `docs/12` | State | Where, and what covers it |
|---|---|---|
| Custom titlebar with native fallback (`FR-UI-012`) | done before: WP-08, WP-13. New: automatic fallback on X11; the title in fullscreen on macOS; the app id of Linux; the shadow of Windows | `ferrum-platform` `window_manager/tests.rs` (the rule, its deadline and the question to a fake X server); `ferrum-ui` `the_title_is_painted_at_the_edge_in_fullscreen_on_macos`; `ferrum-app` `app/projects/tests/frames.rs`, `fullscreen_is_not_maximized` |
| macOS menu bar and Quit (`FR-UI-014`, `FR-SESS-001`) | new; the open item of WP-13 is closed | `ferrum-app` `menu/tests.rs`, `app/projects/tests/menus.rs`, `tests/real_window.rs` (in CI only: it opens windows); `ferrum-ui` `window/menu_bar_tests.rs`, `window/covered_tests.rs`; `quit_closes_every_window_as_the_last_one_closes`, `a_window_that_closes_after_a_cancelled_quit_goes_alone`, `an_app_that_the_system_ends_does_what_closing_does`, `an_app_whose_daemon_does_not_listen_ends_all_the_same` |
| Secure Keyboard Entry (`docs/11` §3) | new | `ferrum-platform` `secure_input.rs`; `ferrum-app` `the_secure_entry_is_held_only_when_wanted_in_front`, `the_secure_entry_is_checked_only_while_it_is_on` |
| Option-as-Alt (`FR-TERM-008`) | the setting was there; the keys that compose accents (e, i, n, u, backquote) ignored it. Fixed | `the_system_composes_with_the_option_keys_that_are_not_alt`, `the_system_is_told_which_option_keys_are_alt` |
| Windows manifest (`FR-UI-013`, `NFR-PORT-01`) | new, in both programs; no console window | `ferrum-app` and `ferrum-daemon` `tests/windows_manifest.rs` |
| AltGr (`FR-TERM-008`) | done before (WP-08), had no test | `altgr_types_its_character_and_ctrl_alt_stays_a_chord` |
| Right click, primary selection (`FR-TERM-014`) | done before (WP-11) | MV-11-3 |
| IME (`FR-UI-016`) | done before (WP-08); new: the window says it is a terminal | MV-08-5, MV-16-11 |
| Notarization (`FR-DIST-004`) | steps written, not enabled and not run | `packaging/macos/README.md` |

On the maintainer's Mac, 2026-12-24, debug build, the real app with directories of its own: the menu, `Cmd+Q`, *Ask*
with two windows, closing one of two without a question, *Never*, the end by the system, the title in and out of
fullscreen, and Option+e and Option+n as Alt all did what they should.

PROVISIONAL (maintainer to confirm):

- *Quit* is a command of all systems, in the palette; `Cmd+Q` and, for *Minimize*, `Cmd+M` are defaults on macOS only.
- When the system ends the app nobody can be asked: *Ask* keeps the sessions, *Never* ends them.
- When *Never* cannot end the sessions as the system ends the app (no connection, a write that fails, or a daemon
  that does not read for 2 s), they go on and the next launch says so in the status bar.
- *Secure Keyboard Entry* is off at every launch; it is not a stored setting.
- The first window waits at most 500 ms for the X server's answer about the window manager, then has the native
  titlebar.
- X11 window managers taken for tiling: awesome, bspwm, dwm, herbstluftwm, Hyprland, i3, leftwm, qtile, spectrwm, the
  XWayland one of wlroots, xmonad; and any without `_NET_WM_MOVERESIZE` or EWMH. With them the setting *Custom* has no effect.

Not verified: everything on Windows (manifest, shadow, no console) and on Linux desktops was only checked by the
compiler and the pure tests; the exact steps are MV-16-1 to MV-16-14. **Not measured** (optimization phase): memory,
start, flood latency, and the size of `ferrum`, which was 53 KB under its limit of 6 MB before this and has `muda` now.

In the pass-through mode every key is the program's, `Cmd+Q` and `Cmd+H` too
(`docs/09` §7), except the shortcut that leaves it; an item of the menu that is clicked always does what it says.

Seen in the real app (macOS 27): *Secure Keyboard Entry* is off at launch, held once checked, let go for another app
and after `kill -9`; *Minimize* and *Hide* clicked; *Quit* clicked over Settings asks, and Escape gives Settings back;
with `ferrumd` stopped and *Never*, the system ends Ferrum at once and `window.toml` has the new size.

Open question for the maintainer: macOS keeps `Cmd+Opt+Esc`, the shortcut of `docs/09` §7 for the pass-through mode,
for its *Force Quit* window, and Ferrum never sees it. The default stays until the spec changes. While the mode is on
the status bar starts with *Pass-through on · click to end*, also over a notice or with the daemon away, and a click
there ends it (`window/pass_through_tests.rs`); so do the command palette and another shortcut chosen in Settings, also
one chosen while the mode is on. The menu bar has no item for the mode.

The stale cursor seen while writing the user documentation (2026-12-24) was lost damage, in five ways, found by
`ferrum-ui` `window/repaint_tests.rs`: two windows go through the same random steps, one painting into buffers by their
age and the other whole.

- A row that came back to what the buffer to paint already held (a cursor that blinks or returns) was no damage, though
  the frame on screen showed another: with the buffers of macOS in turn, that frame was never presented.
- A frame with no damage is not presented, but was counted, so later buffers were compared with the wrong frame.
- After a forced repaint (a layout, an overlay closed) only the next buffer was repainted; the others kept old pixels.
- The round corners of panels blended with themselves again at each frame. A window with a panel open repaints whole.
- The borders of panes were painted before the rows, and their band in the window's background: wrong in reverse video.

## WP-18 Packaging, updates, releases (stacked on the several windows)

Decisions: ADR 0030. **Nothing was published, no release tag, account or key was made, and `release.yml` has
never run.**

| Requirement | What there is | Covered by |
|---|---|---|
| `FR-DIST-001` | `cargo xtask dist`: `.dmg` on macOS; `.deb`, `.rpm`, AppImage, `.tar.gz` on Linux; `.msi`, `.zip` on Windows | the macOS package was built, opened and run; the others are not (below) |
| `FR-DIST-002` | `ferrum-update` checks once a day at most, by itself when the setting allows it, or for *Check now*, which shows the last result and the time of the next check in between; checks signature, size, hash and that the version runs; the next start uses it | `ferrum-app` `src/update/`, `app/projects/tests/updates.rs` |
| `FR-DIST-003` | templates of winget, Homebrew, Scoop and AUR, filled in by `cargo xtask dist manifest` | `every_manifest_of_a_package_manager_is_filled` |
| `FR-DIST-004` | `docs/user/install.md` (warnings, sums), `docs/release/signing.md` (what is off and what it needs) | by reading |
| `FR-DATA-005` | the check is the only request; with no key in the build it makes none | `without_a_key_there_is_no_update_and_no_request` |
| `docs/06` §8 | `release.yml` (tag, or a dry run by hand) and `cargo xtask release prepare [--dry-run]` | `actionlint`; the choice of the channels with a stand-in for `gh` |
| `docs/11` §6 | packaging smoke in `ci.yml`: build, install, run and remove, on the three systems | `actionlint`; it has not run yet |
| `docs/10` §6 | every package has the licenses of the font and of the linked crates | `the_programs_carry_the_notices_of_what_they_link`, `the_installer_has_every_file_of_the_folder` |

Each result of *Check now* names its own cause (`wp18-r4`): a missing updater, no connection, an error
of the page, a package that is not signed or not usable, no room, an update that could not be put in place.
Without a release yet it says that this is the newest version.

Hostile input, each with a test: another key, a changed comment, file or manifest, an older version, a withdrawn one,
unknown hosts, `http`, endless redirects, files over their size, archives that unpack to too much, paths that leave
the folder, links, a version that does not run, a stop after every replaced file, a file that cannot be replaced, and
a second try that fails after a first one that stopped. Each limit and each step of going back was taken
out once (28 changes), and a test failed.

Measured on the maintainer's Mac (Apple M2, macOS arm64, release), 2026-12-24:

| Measurement | Result |
|---|---|
| `ferrum` | 6 230 368 bytes: **33 200 more** than the 6 197 168 of `7ab9d6ba`, before this package; 230 368 over the 6 MB |
| `ferrumd` | 3 405 984 bytes, the same as before |
| `ferrum-update` (new) | 2 146 896 bytes |
| Test suite | 1 713 passed, 0 failed, 22 skipped |
| `.dmg`, download of an update | 5 830 802 and 5 763 630 bytes |
| Updates of `Ferrum.app` with these programs, staged by hand | a normal one; one stopped after the first file and finished by the second start; the same with a second start that fails, which put every file back; one that waited for a running `ferrum`; one that could not be undone, was told, and was finished by the next start; a start that met a held lock went on after 15 s; one of the version before an update started over once. The signature was valid and the daemon ran each time |
| A request to `github.com` with the system's certificates | 200, and 302 for the latest release |

**Size (`NFR-SIZE-01`)**: with the code for HTTPS in `ferrum` it would grow by 1.15 MB, so it is a program of its
own. The 33 KB that stay fit in the 54 KB Linux x86_64 had, but that was before the other packages of this
stack: not measured there. The gate was not touched.

**PROVISIONAL**, the maintainer's to confirm:

- WiX 5.0.2, not 7: later ones ask for a maintenance fee.
- The `.msi` counts as a package manager, so it does not update itself.
- The beta channel is a GitHub release called `channel-beta` that each release rewrites.
- The identifiers `io.github.juandiazcar.ferrum` (macOS, AppStream) and `Ferrum.Ferrum` (winget); the names `ferrum` for
  the `.deb`, `.rpm`, AUR package and cask.
- The libraries the `.deb` and `.rpm` recommend.

Not verified:

- Linux and Windows packages: no such system here. The layout of the `.deb` was looked at with empty programs; the `.rpm`, the
  AppImage and the `.msi` were never made. The code was type-checked for both systems.
- **Not done, waits for the CI phase**: the dry run of `release.yml`, `AC-DIST-01` on a pre-release tag, and the first run
  of the packaging smoke.
- Signing with accounts, and the manifests with the package managers' own tools.
- The `gh` commands of `docs/release/signing.md`: the maintainer runs them. Until then a tag is refused.
- Memory, latency and start time with the updater: not measured. A start reads two small files more.
- `MV-18-1` to `MV-18-11` in `docs/manual-verification.md`.

**For the maintainer**: on Linux `winit` builds in `wayland-protocols-plasma`, declared MIT, whose files of KDE's protocols
(`blur.xml` among them, which `winit` uses) say LGPL-2.1-or-later. That license is not in the list of `deny.toml`, which
reads only what a crate declares. The packages carry its text; whether that is enough is not decided.

Known gap: `ferrum.exe` has no icon of its own (the shortcut has); it needs a resource, next to WP-16's manifest.

The maintainer made the update key on 2026-12-24: its public half is `packaging/minisign.pub`. The two secrets are still
those of the repository. Next: the commands of `docs/release/signing.md`, which move them to the environment
`release`, then a dry run of `release.yml`. The risks that stay (no expiry of the manifest, two files of the beta
channel, tools pinned by version) are listed there.

With the key in the build, every `ferrum` started with an empty state directory asks GitHub once, also in
measurements and tests by hand.

## Several windows (`FR-UI-018`), stacked on WP-13

A second window is a window of the same `ferrum` process, with its own project, whose name is in its title. The spec does not say
"process", but `docs/03` §2 budgets one process and one glyph cache and `docs/02` §5 one IPC thread; a second
process would add its own of each. That alternative was not measured. The connection, threads, glyphs,
settings and theme are shared, so a changed setting is in force in every window with no message between them.

| Point | Behavior | Covered by |
|---|---|---|
| Where a project opens | `window.open_project_in`, from the sidebar, the quick switch, the recent projects, *New project* and the quick terminal; *New window* is `Ctrl+Shift+S` / `Cmd+N` | `a_project_opens_where_the_setting_says`, `a_new_project_opens_where_the_setting_says` |
| A project another window shows | that window comes to the front; no session is in two windows, so sizes, input, focus, questions and bells are one window's | `a_project_that_is_shown_is_gone_to`, `a_bell_rings_in_one_window` |
| Answers and helpers | go to the window that asked | `an_answer_goes_to_the_window_that_asked`, `a_window_does_not_end_the_transfer_of_another` |
| Closing | only the last window asks or ends sessions; the sessions of one that closed get no frames | `only_the_last_window_asks_about_the_sessions`, `a_closed_window_leaves_its_sessions` |
| Images | one request for pixels at a time in the whole process, as the daemon remembers one; the answer goes to the window that asked. The windows that show images share the cap, and get it back | `two_windows_load_their_images_with_one_request_a_piece`, `the_windows_that_show_images_share_the_room_for_them` |
| What an import unpacked | is removed when its dialog or its window closes, whatever the other windows do and also without a daemon; the last window and *Quit* too, by helpers that go on after the app. Only an import under way at the exit keeps it, for the next start to finish or undo | `what_a_window_unpacked_is_removed_with_its_dialog`, `an_import_of_a_closed_window_ends_by_itself`, `the_end_of_the_app_removes_what_its_windows_unpacked`, `an_exit_starts_every_removal_but_that_of_the_import_it_ends` |
| The daemon is away | the text, the projects and the title stay as they were; a new titlebar style waits, as a window made then would be empty | `the_title_stays_while_the_daemon_is_away`, `windows_are_not_made_again_while_the_daemon_is_away` |
| What each window has by itself | events, title, size, branch, blink, paste, drop, visibility: tested with two windows that need no display (`window/fakes.rs`) | `app/projects/tests/seen.rs` |
| The daemon restarts | each window finds its project again | `every_window_finds_its_project_again_when_the_daemon_restarts` |
| Two real windows and a real daemon | `cargo xtask memcheck` runs them | `ferrum-daemon` `tests/ui_windows.rs` |

Writers: a setting or shortcut is read, compared and written under the lock an import takes
(`.import-config.lock`). Before, two processes lost changes: in the test all 40 of one. The IPC thread never waits
for the lock: it tries again every 10 ms while it does its other work, keeps the order of the changes, and after half
a second tells the user of each one that was not saved. (`docs/02` §5 allows no other thread.) `window.toml` is merged
under a lock of its own, without the projects the daemon no longer has. The layouts have one writer, the daemon.

Measured on the maintainer's Mac (Apple M2), macOS, 2026-12-23:

| Measurement | Result |
|---|---|
| Reference scenario, one window (`AC-MEM-01`), release, `phys_footprint`, 3 runs (load 7.6 to 8.0) | UI 28.53 / 28.46 / 28.43 MB, daemon 12.22 / 12.37 / 12.24 MB, combined 40.75 / 40.83 / 40.67 MB (WP-13: 40.81 to 41.85); gate 50 MB |
| What a second window adds, 1440x900, 10 s idle, 3 runs (load 10 to 12) | 16.38 / 5.98 / 16.37 MB, on a UI of 21.60 / 26.71 / 21.46 MB: most of it is the window's surface, which macOS holds in one to three buffers of 5.2 MB |
| CPU time of `ferrum` with two windows, idle (`ps`, every second for 8 s, 3 runs) | did not grow (steps of 0.01 s) |
| Release binaries, macOS arm64 | `ferrum` 5 963 248 bytes (WP-13: 5 946 672, so 16 576 more; 36 752 under the 6 MB), `ferrumd` 3 241 120 (the same) |
| Flood latency (`NFR-PERF-04`, limit 10 ms) | **2 of 10 runs over the limit** (load 5.6 to 7.9): p99 0.44 / 0.44 / 12.42 / 0.46 / 0.53 and 1.10 / 21.19 / 1.33 / 0.46 / 0.84 ms; open, below |
| Full gate and Rust 1.97 | the whole gate and 1.97 passed at `108e91cb` (1 568 tests, 21 skipped; the script's typos step stopped at the bytes of a PNG of WP-13); `fmt`, `clippy` and the tests again with the commit after it (1 569 passed) and on `wp13-r3`: 1 605 passed, 21 skipped |

After the audit (2026-12-24, on WP-15 and WP-16; no measurement series):

| Check | Result |
|---|---|
| A 360x360 image in the real app, requests for pixels, 3 runs each | one window 8 / 8 / 8; two windows at once 16 / 16 / 16, both images whole (before: 12 908 / 12 300 / 973) |
| Whole suite, both cases of `ui_windows.rs` | 1 659 passed, 21 skipped; both passed |
| The auditor's mutations of the windows' rules | each is caught by a test (one temporary file name is the design again, under the lock) |
| `ferrum`, release, macOS arm64 | 6 213 792 bytes: 213 792 over the 6 MB, with WP-15 and WP-16 in it; what each adds was not measured |

PROVISIONAL (the spec does not say):
- A project is in one window at most. *Next* and *Previous project* pass over those of the other windows.
- *New window* shows the project used last that no window shows, else none, and starts no session. It opens
  48 physical pixels beside the one it was asked for in. An empty one does not take a project made meanwhile.
- With *New window* as the setting, a window without a project is used first.
- Closing one of several windows never asks and keeps its sessions.
- Ferrum starts with one window; `window.toml` has the size and place of the last one closed.
- The image cache's cap is shared in equal parts by the windows that show images.
- After a restart of the daemon that left no session, one window opens its project, as at startup, not each of them.
- A titlebar style changed while the daemon is away is in force when it is back.
- `CASCADE` (48 px) and `CONFIG_WAIT` (500 ms) are constants, recorded in `docs/14` Q-30, not settings.
- A window's title is `<project> - Ferrum`, or `Ferrum` without a project.

Open items / not verified:
- **Two documents disagree on the key of *Quick switch* on Linux and Windows**: `FR-PROJ-006` says `Ctrl+P`, which the
  code has since #122, and `docs/09` §6 and §7 say `Ctrl+Shift+O`. For the maintainer; no command has it.
- **Flood latency (`NFR-PERF-04`): 2 of 10 runs were over 10 ms** (12.42 and 21.19 ms) on a machine other
  builds shared; WP-13 had 5 of 5 under 0.3 ms. The cause is not known. This change leaves the daemon's sources as they
  were: it reaches the daemon only in the name of the temporary file of a project that is written. Alternating
  runs against the base were not finished, so a regression is not ruled out. For the optimization phase.
- **Size (`NFR-SIZE-01`): on `wp13-r3` `ferrum` is 6 045 312 bytes, 45 312 over the 6 MB**, and `ferrumd` 3 389 456.
  `wp13-r3` takes the size profiles of single crates out of `Cargo.toml`; how large it is without this change was not
  measured (on `wp13-r2` this change added 16 576). For the optimization phase.
- Every other number above was taken on `wp13-r2`; memory and flood were not measured again on `wp13-r3`. Latency
  (`cargo xtask latency`) and the soak were not measured at all.
- Clippy for Linux and Windows (x86_64) ran on `ferrum-config`, `ferrum-ui` and `ferrum-app` with stand-ins for the C
  compiler: clean but for four Windows findings older than this change, which will fail the Windows lint:
  `ferrum-daemon` `os_source.rs` 35, 56 and 67, and `ferrum-app` `pick.rs` 119.
- **The 50 MB gate is of one window**, as `docs/03` §1 defines the scenario. With two at the reference size the
  sum of the numbers above can be over it, by the second surface: the maintainer decides whether to budget it.
- What the last window unpacked stays until the next start of Ferrum if the daemon does not read at the exit: the IPC
  thread, which starts the removal, waits for it. The exit was tested with helpers and windows of the tests, not in the
  real app: MV-WIN-7.
- A crash of `ferrum` takes all its windows. The sessions go on in the daemon.
- The daemon knows one cell size, so with windows on displays of different scale images can be less sharp in one.
- Wayland lets no program raise its window: the compositor is asked to mark it.
- Two `ferrum` processes started by hand can show one project; the daemon keeps the last size and layout sent.
- While an import runs, a changed setting is refused after half a second, in which the IPC thread passes on no frames.
- Seen in renders of both windows on macOS (scale 1), not as they lie on the desktop. The raising, the Dock, tabs and *Quit*:
  MV-WIN-1 to MV-WIN-7. Nothing ran on Linux or Windows.

## WP-13 Settings UI, themes, keybindings (stacked PRs: config → themes → ui → daemon → platform → app → bell → tint → close → recipes → recent → ligatures → docs)

**WP-13 does not merge before multiple windows (`FR-UI-018`)**, the change stacked on this one (section
above), which gives *Open projects in* its effect.

Every setting of `ferrum-config` is described once, in the table `GROUPS` of `ferrum-ui`
`strings::settings` (key, label, help, kind); the pages, the search over all sections, *Reset section*,
*Reset all* and the shortcut editor are drawn from it. A change is checked by the model, in force at
once, written by the IPC thread and then told to the daemon (`ReloadSettings`, protocol 1.7, which
keeps the bytes of 1.0–1.6). The file is the truth: what cannot be stored is taken back, and a list
that changed on disk meanwhile is refused and shown again, never edited by its old place. Imported settings go the same way, so an import no longer waits for the next start. Also
added: the importers of themes, nine built-in themes, minimum contrast (Q-43), the command palette,
detected shells, the bell, the project tint, the question when the window closes, the startup recipes
of every project (`GetRecipe`/`SetRecipe`, protocol 1.7 too), the projects shown last, and ligatures
(`FR-TERM-019`: off by default, a switch for the font in use that each font keeps for itself in
`appearance.ligature_fonts`, with the shaper of `swash`).

Fixed on the way: a folder picker's late answer filled the next new-project dialog (WP-09); without a
default profile the daemon did not run the login shell; a changed cursor did not show in a session that
printed nothing; the focus ring did not show on a button filled with the accent.

Exit clauses of `docs/12` WP-13:

| Clause | Covered by |
|---|---|
| Every setting reachable | `ferrum-ui` `every_setting_of_the_model_is_in_the_table_once`, `every_kind_is_the_one_of_the_model`, `the_keyboard_reaches_every_setting` |
| Every setting persisted | `ferrum-ui` `a_change_is_checked_applied_and_asked_for`; `ferrum-app` `a_change_is_in_force_stored_and_told_to_the_daemon`; `ferrum-config` `a_patch_keeps_unknown_keys_and_what_others_wrote` |
| Theme importers tested with fixtures | `fixtures/themes/` (written for this repository); `ferrum-config` `every_format_gives_the_colors_of_the_fixture`, `unusable_files_say_why`, `hostile_nesting_and_counts_are_refused`, `no_file_panics`; fuzz target `theme` |
| Live apply | `ferrum-app` `app/projects/tests/settings.rs`; `ferrum-daemon` tests of `ReloadSettings` |
| Keybinding editor, conflict detection | `ferrum-ui` `a_shortcut_is_captured_and_a_conflict_asks`, `keys_that_already_run_a_command_ask_whatever_the_layout`, `every_letter_that_is_captured_is_found_again`, `a_control_character_is_taken_from_the_programs_only_when_asked`; `ferrum-app` `shortcuts_are_changed_reset_and_imported` |
| Command palette | `ferrum-ui` `the_palette_lists_every_command_and_runs_one` |

Sections of `docs/09` §8:

| Section | Where it is, and what is not in effect |
|---|---|
| Appearance | `strings/settings/appearance.rs`; ligatures: `ligatures_are_a_switch_for_the_font_in_use`, `ferrum-app` `ligatures_are_drawn_once_they_are_on_for_the_font`, golden `text_ligatures`; opacity is v1.x |
| Terminal | `strings/settings/terminal.rs`; the estimate of the scrollback's memory: `the_scrollback_says_its_memory` |
| Shells & profiles | `overlay/settings/profiles.rs`: `a_profile_is_added_named_and_removed`; detection: `ferrum-platform` `shells/installed.rs` |
| Projects | the list of recent projects: `a_recent_project_is_one_click_away`; startup recipes: `overlay/settings/recipes.rs`, `a_recipe_is_written_session_by_session` |
| Keybindings | `overlay/settings/keys.rs` |
| Window | *Open projects in*: `a_project_opens_where_the_setting_says` |
| Performance & memory | the image cache's cap is also on the Terminal page, beside images; diagnostics: `the_diagnostics_hold_no_names_or_paths` |
| Import / Export | the dialogs of WP-14, and *Import theme* |
| Updates | *Check automatically* and the channel are kept; nothing checks before WP-18. *Check now* opens the page of releases |
| About | version, license, third-party notices |

Measured on the maintainer's Mac (Apple M2), macOS, 2026-12-23, **on `wp13-r2`: before this branch moved
to `wp15-r2` and got its last fixes**. **Not measured since**: memory, sizes, start, flood latency
series, repaint. They are for the optimization phase, and no row below is a pass for the code as it is now.

| Measurement | Result |
|---|---|
| Reference scenario (`AC-MEM-01`), release, `phys_footprint`, 3 runs (load 6.5 to 7.9) | UI 28.43 / 28.80 / 28.90 MB, daemon 12.39 / 12.60 / 12.94 MB, combined 40.81 / 41.40 / 41.85 MB; gate 50 MB |
| Release binaries, macOS arm64 (`NFR-SIZE-01`: 6 and 3 MB) | `ferrum` 5 946 672 bytes (WP-15: 5 449 488), `ferrumd` 3 241 120 bytes (WP-15: 3 208 064) |
| Start to the first frame (`NFR-PERF-05`: 120 ms with the daemon running, 250 ms without), 2 series of 10, timed from outside until the frame was in a file | daemon running: median 100 / 90 ms, largest 108 ms; without it: 123 / 102 ms, largest 140 ms. WP-15, alternating: 89 / 94 (100) and 123 / 102 ms (176) |
| Flood latency (`NFR-PERF-04`, limit 10 ms), 5 runs (load 4.0 to 5.7) | p99 0.27 / 0.28 / 0.29 / 0.29 / 0.28 ms |
| Full repaint 200x60 without ligatures (`NFR-PERF-03`), medians of 3 runs alternating with the commit before them (load 2 to 4) | dense 0.773 ms (before: 0.777), typical 0.398 (0.406), dense at scale 2 2.06 (2.07) |
| The same, dense, with ligatures on | 1.67 to 1.76 ms |
| `cargo +nightly fuzz run theme`, 91 s | 878 852 runs, no finding |
| `wp13-r3`, not `wp13-r2`: `fmt`, `clippy`, `nextest`, doctests, `deny`, `check-deps`, typos, machete, docs, features and Rust 1.97 | pass but for one of 1 589 tests (17 skipped): the flood test read over its limit in the suite, with other builds running (load 9 to 15). Alone it passed twice (load 7.6 and 7.9) |

PROVISIONAL (the spec does not say; the constants are in `docs/14` §2 Q-30):
- Closing the window with sessions running asks, *Keep running* focused; a second request to close
  leaves at once and keeps them. *Quit* in the macOS menu keeps them without asking.
- `appearance.minimum_contrast` is 1 (off) by default; the project tint is 8 % when it is on.
- The bell rings at most once in 240 ms. Wayland has no sound.
- *Reset* asks for a second press instead of a dialog.
- Shells, profiles, scrollback and limits are for new sessions.
- The settings stay in reach without a shortcut or Ferrum's titlebar: *Settings* is always the last
  row of the sidebar, also when it is narrow.
- The projects shown last are kept in `window.toml` and listed in Settings, Projects, where `docs/09`
  §8 names them.
- A theme's `[fonts]` are used while the setting still has its default value.
- Ligatures are drawn within runs of ASCII of one style, off the cursor's cell, and never with letter
  spacing. *End sessions* without a connection waits for it; closing again leaves them running.
- Light themes are refused, as v1.0 has none. From a Windows Terminal `settings.json` the dark
  schemes are taken.
- A color change attaches the panes again, so one scrolled back returns to the live screen.
- A daemon older than protocol 1.7 keeps its settings until it starts again.

Open items / not verified:
- "Every setting reachable" is met by the table; two have no effect yet, and their help says so:
  *Check automatically* and its channel, whose updater is **WP-18**'s.
- Fonts that draw a ligature as one glyph for several characters are handled but not tested: no font
  in the repository does so. The embedded one substitutes glyph by glyph.
- **`ferrumd` stays over the 3 MB of `NFR-SIZE-01`** (it was before WP-13), and `ferrum` was
  about 53 KB under its 6 MB, both on `wp13-r2`.
- The pages were looked at in renders without a window, every section, the open lists, the capture and
  the conflict at scale 1, and some at scale 2.
  In the real window on macOS: the Appearance page, a search, and a switch turned off, which was in
  `settings.toml` afterwards.
- The lists of themes, fonts and shells are read when the settings open. In one run (debug
  build) they were there within 0.7 s, and the page moves down when they come.
- The system's file dialogs, the opened folder and pages, the sound of the bell, the urgency hint,
  the titlebar switch, WSL and Git Bash were not tried: MV-13-1 to MV-13-10. Nothing ran on Linux or Windows.
- Clippy for Linux (x86_64) and Windows (MSVC) ran on `ferrum-platform` and `ferrum-pty` with their tests and on
  the libraries of `ferrum-proto`, `ferrum-render` and `ferrum-vt`. The others need a C compiler
  for the target (`zstd`), so CI checks them first.
- The question at closing replaces a dialog that is open, and what was typed in it.
- Over 400 lines (`docs/04`), all of them since before WP-13, which added at most 9 to one:
  `ferrum-daemon` `server.rs` 424, `ferrum-proto` `daemon.rs` 418, `ferrum-ui` `strings.rs` 403, others it
  does not touch, and tests (`message_roundtrip.rs` got 28 more).
- *Ligatures* names the font of the settings or of the theme. When that font is not installed, the text
  is drawn in the embedded one and the switch shows no effect.

Next: the optimization phase, then WP-18 per `docs/12`.

## WP-15 Advanced protocols (stacked PRs: vt sync → daemon sync → ui keyboard → vt decoders → vt sixel → vt reflow → vt reports → vt strings → vt kitty → vt deletion → vt iTerm2 → proto → pty → daemon moves → daemon → daemon tests → render → ui → render fix → tests → build → docs)

Found in place: the kitty keyboard stack and flags, undercurl and colored underlines (parse, protocol,
drawing) and a first form of synchronized output. Added: the lock modifiers, media, Hyper, Meta and
`AltGr` keys of the kitty keyboard protocol; synchronized updates that never show half of one when a
program sends them back to back, with the hold as a setting (`performance.sync_hold_ms`); sixel, the
kitty graphics subset and iTerm2's `File=` and `MultipartFile=` with PNG data, in one bounded cache;
protocol 1.6 (`Images`, `GetImage`/`ImageData`, `CellSize`, `Attrs::IMAGE`; the 1.0–1.5 bytes unchanged).

`ferrum-vt` holds where images are, never their pixels: the parser pauses at an image, its owner decodes
it (`ImageJob`, at most 64 KiB of data a step) and hands the picture back. All that images take in the
daemon is reserved in one `ImageRoom` of all sessions before it is allocated: data being sent, sources
that wait, decoder buffers, pictures, and the records of images and placements (72 bytes a placement,
under half a kilobyte a picture; 32 KiB of the room are kept for the lists a command or a reflow makes
for a moment). The window counts pixels, placements (at most 72 bytes) and records (at most 64) in its
half, and leaves out the lowest placements when they alone would fill it. Not counted: protocol messages
on their way, bounded by the limits of a client's buffers. `ferrum-daemon` decodes on the worker, 4 ms at a time in turn with
the other jobs, keeps the pixels of all sessions in half of `performance.image_cache_mib` and sends them
in pieces of 64 KiB, only to a client that asks and whose output drains. `ferrum-ui` keeps the other
half. `ferrum-render` blends the strips of images each row has, under or over the text.

Exit clauses of `docs/12` WP-15:

| Clause | Covered by |
|---|---|
| Kitty keyboard protocol, full (`FR-TERM-008`) | `ferrum-ui` `input` tests `kitty_locks_are_sent_with_keys_without_text_or_under_flag_8`, `kitty_modifier_lock_and_media_keys`; `ferrum-app` `keys/held.rs`; `fixtures/vt/keyboard/kitty_*`; manual MV-08-9, MV-15-7 |
| Kitty graphics subset (`FR-TERM-012`) | `ferrum-vt` `tests/kitty_graphics.rs`, `fixtures/vt/images/kitty__*`; manual MV-15-1 |
| Sixel (`FR-TERM-013`) | `ferrum-vt` `tests/images.rs`, `src/image/tests.rs`, `fixtures/vt/images/sixel*`; manual MV-15-2 |
| iTerm2 inline images (`FR-TERM-009`) | `fixtures/vt/osc/osc1337_file__*`, `ferrum-vt` `tests/image_transfers.rs` `an_inline_image_comes_whole_or_in_parts`; manual MV-15-3 |
| Bounded image cache (`FR-TERM-012`, `FR-TERM-013`, `docs/03` §2) | `ferrum-vt` `tests/alloc_images.rs` `images_take_no_more_than_their_room` (`dhat`: 18 kinds of images, the unfinished and refused ones included, beside sessions whose lists are full on both screens), `a_session_sends_one_image_at_a_time`; `ferrum-daemon` `an_image_nobody_sends_to_its_end_is_given_up`, `an_image_that_comes_a_byte_at_a_time_is_given_up_too`, `server/tests/images.rs` `the_images_of_all_sessions_share_one_budget`, `pixels_are_freed_with_the_image`; `ferrum-ui` `panes/images/tests.rs` `all_panes_share_one_budget`, `the_places_of_images_are_part_of_the_budget`; `ferrum-vt` `the_number_of_images_is_bounded` |
| Hostile images (`docs/10` §3 items 3, 8, 9, 11) | `ferrum-vt` `tests/image_limits.rs` (not a unit test: Miri runs those, and these decode megabytes) `a_decompression_bomb_is_inflated_only_as_far_as_the_image_goes`, `hostile_sixel_data_is_bounded`, `a_step_reads_a_little_of_the_data_whatever_it_says`; `tests/image_work.rs` (work of a parser step, counted; a transparent image over many, and room made among many pictures, cost what they do among few); `ferrum-ui` `terminal/images/tests.rs` `a_row_is_covered_a_bounded_number_of_times`; `src/image/tests.rs` `a_png_file_that_declares_more_than_it_has_costs_nothing`; `tests/fuzz_seeds.rs`, `tests/chunking.rs` and the fuzz target `parse` with images on |
| Images stay with their text while the console repaints after a resize (Windows holds rows back) | `ferrum-vt` `tests/repaint.rs` `images_stay_with_their_text_wherever_the_repaint_starts`, `images_on_the_first_lines_survive_a_repaint`, `an_image_shown_before_the_repaint_stays_with_its_text` and two more; manual MV-15-8 |
| Undercurl and colored underlines | `ferrum-render` `tests/golden.rs`, `ferrum-proto` `tests/golden.rs`; manual MV-15-6 |
| Synchronized output tuned (`FR-TERM-007`) | `ferrum-vt` `the_end_of_an_update_stops_the_step`; `ferrum-daemon` `an_update_followed_by_another_is_shown_whole_and_alone`, `an_update_that_never_ends_is_shown_after_the_hold`; manual MV-15-5 |
| Another session never waits (`NFR-PERF-04`) | `ferrum-daemon` `output_after_an_image_waits_for_it_and_other_sessions_do_not` |
| Images, resizes, a search and a transfer all go on | `ferrum-daemon` `worker/tests/mixed.rs` `searches_images_resizes_and_transfers_all_go_on` |
| Export and import | `ferrum-daemon` `history/tests.rs` `an_image_is_left_out_of_an_export`, `an_import_shows_no_image`; `server/tests/images.rs` `an_import_that_replaces_a_session_frees_its_images` |
| A renewed X11 surface shows them again | `ferrum-render` `paint/image/tests.rs` `a_new_buffer_gets_the_image_again` |
| Older peers | `ferrum-daemon` `an_older_client_gets_neither_images_nor_marks`; `ferrum-ui` `an_older_daemon_is_told_nothing_and_neither_with_images_off`; `fixtures/proto/` |
| Memory unaffected when unused (`NFR-MEM-01`) | `Cell` still 16 bytes (`const` assert, `cell.rs`), measured below |

Measured on the maintainer's Mac (Apple M2) on 2026-12-22 and 23, on WP-14 but where a row
names `wp12-tip`. **The rows of memory, binary sizes, flood latency and waits are of `wp15-r2`: they
were not measured again after the fixes of its verification** (open item below):

| Measurement | Result |
|---|---|
| Reference scenario, no image shown (`AC-MEM-01`), release, `phys_footprint`, 3 runs (load 4.0 to 5.2) | UI 23.64 / 28.87 / 28.84 MB, daemon 12.34 / 12.50 / 12.55 MB, combined 35.98 / 41.37 / 41.39 MB; gate 50 MB |
| The same on `wp12-tip` (load 5.1 to 7.3) | combined 40.65 / 40.90 / 35.93 MB (the UI of the third run read 23.09 MB, the others 28.05 and 28.38), daemon 12.60 / 12.52 / 12.85 MB |
| Allocations in steady state with images on and shown (`dhat`: `ferrum-vt` `alloc_parse`, `ferrum-daemon` `alloc_frame`, `ferrum-render` `alloc_paint`, `ferrum-ui` `alloc_frame`) | 0 |
| Release binaries, macOS arm64 (`wp14-q`: 5 498 528 / 3 091 744) | `ferrum` 5 515 056 bytes, `ferrumd` 3 356 400 bytes |
| The same with the size profile of the WP-14 follow-up (`build: compile the release for size outside the hot crates`) on top | `ferrum` 4 443 760 bytes, `ferrumd` 2 729 904 bytes |
| Flood latency (`NFR-PERF-04`) alone, 6 runs in turn with 6 of `wp14-u` (load 5.7 to 7.5) | p99 0.38 to 9.25 ms, median 0.86 ms; `wp14-u` 0.43 to 5.97 ms, median 0.81 ms; limit 10 ms. One run before them, as other builds began, read 10.11 ms and failed |
| The same in a Linux container, 4 runs alternating with `wp12-tip` | p99 0.86 to 2.30 ms; `wp12-tip` 0.95 to 1.42 ms |
| Waits of the reflows beside a search, images and transfers without a pause (`mixed.rs`), in a Linux container with 4 CPUs beside the import test and the other daemon tests, 6 runs each in turn (4 000 to 7 700 waits) | median p99 77 ms on WP-14 without images; 106 ms with images (worst wait 516 ms); 64 ms (worst 100 ms) since the queue has a turn between an image and a search; p50 47 / 54 / 44 ms. Search and image share the time for it, so each takes about twice as long while both run and sessions are resized all the time |
| `cargo +nightly fuzz run parse`, images on, 15 minutes | 398 157 runs, no crash, no timeout |
| The same after the audit fixes, 10 minutes; `decode` of `ferrum-proto`, 2 minutes | 243 773 runs; no crash, no timeout in either |
| `parse` after the fixes of the verification, 10 minutes | 222 250 runs, no crash, no timeout |

The hostile inputs of the audit, 64 KiB of commands in one parser read or one image (Apple M2,
release build, load 10):

| Input | Before | Now |
|---|---|---|
| kitty placements with `r=9999` | 854 ms in one step | 97 steps, the longest 0.55 ms |
| `a=d,d=c` with 255 sixels and 1 024 placements | 279 ms in one step | 54 steps, the longest 0.63 ms |
| Newlines in a scroll region with 1 024 placements | 108 to 129 ms | 3.8 ms (3.7 ms without an image) |
| Up and down in that region | 37 to 64 ms in one step | 86 steps, the longest 0.57 ms |
| Window of 1440 x 900 under 1 024 translucent images | 2 150 to 2 200 ms a frame | 8.3 to 8.4 ms a frame |
| PNG of 16 MB of empty `IDAT` chunks | a step of 449 to 931 ms, peak 37.8 MB | refused while it is sent, peak 1.05 MB |
| The same of 0.96 MB | a step of 25.4 ms, peak 2.36 MB | longest step 0.08 ms, peak 1.00 MB |
| PNG of 16 MB of unknown chunks | a step of 27 to 121 ms | refused while it is sent, peak 1.05 MB |
| zlib stream of 16 MB of empty blocks | a step of 31 to 89 ms | refused while it is sent, peak 1.05 MB |
| Interlaced PNG 2000 x 2000 | a step of 16 ms, peak 17.9 MB | refused, peak 0.17 MB |
| PNG 2000 x 2000 | peak 2.03 MB | peak 1.51 MB (cap 1.57 MB) |
| 15 MB of an image that never ends | 12.6 MB held for good, peak 18.9 MB | refused at 1 MiB, 0.01 MB held, peak 1.06 MB |

Those of the verification that followed (the same program on the code before and after the fixes, one
after the other, load 15 to 26; best of 3 to 5):

| Input | Before | Now |
|---|---|---|
| A transparent sixel of 30 bytes over 250 images, 80 x 24 cells | 0.50 ms in one call | under 0.01 ms; 0.23 ms with cells erased in every row |
| The same, 180 x 50 | 2.4 ms | 0.01 ms; 0.31 ms |
| The same, 400 x 120 | 12.1 ms | 0.06 ms; 0.35 ms |
| 220 kB of an image that needs room, with 4 sessions of 250 pictures each | 2.0 ms in one call | 0.14 ms |
| The same with 10 sessions | 12.1 ms | 0.14 ms |
| The same with 20 / 40 sessions | 48 / 191 ms | 0.14 / 0.14 ms |
| Placements of ten sessions, both screens full (20 480) | not counted | 1 497 520 bytes, all inside the 1 572 864 of the daemon's half |
| A kitty transfer of 1 MiB and an unfinished sixel of 0.5 MB in one session | both held | the first is given up: 0.51 MB held |
| A byte of an image now and then | 1 MiB held for good | given up after 60 s in all |
| One look at all 256 images and 1 024 placements, as after each output | 0.013 ms | 0.013 ms |

PROVISIONAL:
- Caps Lock and Num Lock are inferred from the keys typed: `winit` 0.30 reports neither. The Mac's
  keypad has no Num Lock, and Hyper and Meta are sent as keys but not as held modifiers.
- The hold of a synchronized update is a setting, 150 ms by default as before (`docs/14` Q-30).
- The image cache is split half to the daemon and half to the UI, since `docs/03` §2 caps both
  together; what a picture gets is what its data and decoder leave of the half, at least 1/32 of it. A
  larger one is averaged down while it is decoded; past the half the images used longest ago go, over
  all sessions. A picture is refused when even that is not free.
- One image may send two thirds of the daemon's half, so 1 MiB by default, and the hard cap of
  `docs/03` §2 refuses real pictures (measured with PNG files of macOS's desktop pictures, noise-rich
  photos, square; the picture kept is in brackets):

  | Picture | Bytes | Result |
  |---|---|---|
  | photo 480 x 480 | 0.20 / 0.23 / 0.33 MB | shown (468 / 464 / 432 px a side) |
  | photo 640 x 640 | 0.34 / 0.40 / 0.55 MB | shown (432 / 412 / 365) |
  | photo 800 x 800 | 0.53 / 0.64 / 0.83 MB | shown (370 / 329 / 253) |
  | photo 1024 x 1024 | 0.90 / 1.11 / 1.34 MB | the first shown (217), the others **refused** |
  | photo 1280 x 1280 | 1.45 / 1.82 / 2.07 MB | **refused** |
  | photo 1920 x 1920 | 3.50 / 4.45 / 4.78 MB | **refused** |
  | flat 2000 x 2000 (a drawing) | 0.02 MB | shown (515) |
  | raw RGBA 512 x 512 | 1.05 MB | shown (346) |
  | raw RGBA over 512 x 512 | over 1.05 MB | **refused**: also a program that sends the raw pixels of a full window |
  | interlaced PNG 600 x 600 RGBA | 0.002 MB | **refused**: its frame does not fit |

  So most photos from a camera or a full-screen screenshot need `performance.image_cache_mib` raised
  (one image may send a third of it) or to be made smaller. The alternative is a larger cap in `docs/03`.
- An image of which nothing comes for 5 s, or that is not whole after 60 s, is given up (`ETIMEDOUT`).
  A session sends one image at a time: another one, of any protocol, gives the first up.
- A transparent image takes from the sixel and iTerm2 images below it only the cells they lost. When
  those are over 256 separate areas, or the pieces would not fit the limits, the image below stays whole.
- Of the images on a row of cells the topmost ones are blended, up to four times the row's width.
- An export leaves images out: blanks stand for the cells of a sixel or iTerm2 image, and an import
  reads the sequence of an image in a file as text. Imported settings change the daemon's half at
  once; the window's changes when Ferrum starts again, as its other settings do.
- Limits: 10 000 px a side (kitty's), 64 megapixels, 256 images and 1 024 placements per session, 4 s
  to decode one, 16 384 units of work with images in a parser step (a line scrolled, 16 placements).
- Images are on, and announced in DA1, only once a client says how large its cells are; without one
  there is no way to size them.
- After a sixel image the cursor is at the image's first column, on its last row.
- `png` (in the lock file) with `flate2` (in it through `png`) instead of the `image` crate; so iTerm2
  images are PNG only.
- An image of iTerm2 given both sides keeps its proportions without being centered.
- The part of a sixel or iTerm2 image past a narrower screen is cut and does not come back.
- The UI shows an image once it has all of it, and scales it to the nearest pixel when painting.
- The selection, highlights and a block cursor cover images under the text and on cells; a cell whose
  explicit background is the default color shows images below `i32::MIN / 2`, like the default one.

Found on the way: `ferrum-render` painted only the damage into a buffer that still held a frame of
another layout, so old pixels stayed below the grid after a window lost rows. It repaints now.

Open items / not verified:
- **Not measured since the fixes of the verification (`wp15-r3`)**: the reference memory scenario
  (`AC-MEM-01`), the sizes of the binaries (`NFR-SIZE-01`), the flood latency against `wp14-u`
  (`NFR-PERF-04`) and the waits of `mixed.rs`. Left for the optimization phase; they are not passed.
- **`ferrumd` alone is over the 3 MB of `NFR-SIZE-01`**, as it is without WP-15 since WP-14; with the
  size profile that is a change of its own it is under it on macOS. Its size on Linux and Windows
  with both was not measured.
- Real programs (`kitten icat`, `img2sixel`, `chafa`, `imgcat`) were not run: MV-15-1 to MV-15-4. On
  macOS a script of hand-made streams was looked at in the real window (sixel, kitty PNG over and
  under text, iTerm2, underlines, zoom, resize, `clear`). Nothing ran on Windows; on Linux the tests ran
  in a container (arm64), without looking at a window.
- `imgcat`'s `MultipartFile` was written from iTerm2's documentation and tested with a made-up stream.
- In that container the flood test failed once, during the whole suite and beside a fuzzer; alone it
  passed 4 of 4.
- ConPTY has no field for the size of a terminal in pixels: on Windows a program has to ask with
  `CSI 14 t` or `CSI 16 t`. Whether ConPTY passes sixel, APC and OSC 1337 on was not tested.

Next: WP-13 settings UI, themes, keybindings.

## WP-14 Export/import and migrations in the UI (stacked PRs: config → project → proto → daemon → ui → app → docs)

Done: *Export to a file* and *Import from a file* (two commands with default chords; no settings
panel, which is WP-13's). The archive engine and the migrations are WP-04's; this adds who owns
what and the swap. `ferrum-config`: `swap::Swap` replaces several entries of a directory all or
nothing by renames, keeps a backup and undoes what a failure or a crash cut short, never deleting
what the user changed meanwhile (kept in `changed-<id>-<part>`); the merge
of settings (a key set here stays) and keybindings (by action; a chord taken here is left out and
counted), each archive
file migrated first (`FR-DATA-004`). `ferrum-project`: `transfer`, the jobs and outcomes, and the
remapping of a project's folders, Windows or Unix, to this computer. Protocol 1.5: `StageProjects`,
`ImportProjects` and `Transferred` (1.0–1.4 bytes unchanged).
`ferrum-daemon`: copies its projects, and the history as text with colors when asked, to a staging
directory; checks an import whole, swaps it in under a lock, adopts the settings that came along,
closes the replaced sessions and starts the new ones under their history, in slices of 16 ms, a
file or a move at a time: a client that goes away before the commit has it undone, after it the
import is finished. `ferrum-app`: `ferrum --transfer`, a
helper process that packs, unpacks and swaps the settings, keybindings and themes, so neither the
window, the IPC thread nor the daemon waits for an archive. `ferrum-ui`: the two dialogs; the review
names what an archive brings that can run something or loosen a protection.

Exit clause of `docs/12` WP-14 (`AC-DATA-01`) and the requirements behind it:

| Clause | Covered by |
|---|---|
| `AC-DATA-01` settings, themes, projects, layouts reproduced (unit) | `ferrum-app` `transfer/tests.rs` `an_export_reproduces_everything_on_another_computer` (two temporary homes, each with a real daemon; also history, keybindings, order, and sessions started with the imported profile); `tests/transfer_helper.rs` `the_helper_does_the_job_it_is_given` (the real process) |
| `AC-DATA-01` manual, between two OS | MV-14-1, pending |
| `FR-DATA-002` choose contents, scrollback only when asked for | `transfer/tests.rs` `history_is_exported_only_when_asked_for`; `transfer/tests/refused.rs` `an_export_never_replaces_a_file_and_a_cancelled_one_leaves_none`; `ferrum-daemon` `history/tests.rs`; `ferrum-ui` `overlay/export.rs` tests |
| `FR-DATA-003` merge, replace | `a_merge_adds_and_a_replace_takes_the_archives`; `ferrum-config` `incoming.rs` tests; `ferrum-daemon` `transfer/tests.rs`, `tests/transfer.rs` (live sessions) |
| `FR-DATA-003` paths remapped, asked by the UI | `ferrum-project` `transfer.rs` `windows_paths_move_with_their_sessions_and_recipe`, `unix_paths_move_to_the_deepest_moved_directory`; `ferrum-app` `directories_that_cannot_be_used_change_nothing`; `ferrum-ui` `a_merge_asks_for_the_folders_that_are_not_here` |
| All or nothing | `ferrum-config` `swap.rs` `a_crash_at_any_point_before_the_commit_is_undone`, `a_failure_in_the_middle_moves_everything_back`; `ferrum-daemon` `a_crash_in_the_middle_of_an_import_is_undone_at_the_next_start`; `ferrum-app` `a_failure_in_the_middle_undoes_the_settings_too`; `transfer/tests/crashes.rs`: an import stopped at each of 9 steps, then the window, the daemon and a second import (settings alone, or with projects) in every order, and a recovery while the daemon is still importing; `ferrum-daemon` `an_import_ends_the_one_a_crash_left`, `an_import_and_its_recovery_exclude_each_other`, `an_import_can_be_cancelled_between_any_two_moves`, `an_import_a_reflow_and_a_long_search_all_go_on` |
| No history is lost to a second import | `ferrum-daemon` `a_second_import_waits_for_the_histories_of_the_first` (the daemon answers *busy* until every session has read its own), `a_restart_before_the_histories_are_read_loses_none` |
| An import cut short loses nothing, and what is said is true | `ferrum-config` `swap/tests.rs` `a_failure_at_any_operation_is_undone_or_told_and_loses_nothing`, `an_undo_cut_short_anywhere_is_ended_by_the_next_one`, `an_undo_keeps_what_was_changed_and_nothing_else`; `ferrum-daemon` `a_project_made_before_the_undo_is_kept_and_does_not_stop_it`; `ferrum-app` `transfer/tests/edits.rs` (settings edited and a project made after each of the 9 steps, both orders of start, also after an undo that failed), `transfer/tests/ends.rs` (the daemon goes away or refuses, an undo that fails), `ipc/tests.rs` `a_running_import_outlives_the_connection` |
| No start hangs, no file of a running import is swept | `a_lock_that_another_process_keeps_hangs_nothing`, `a_daemon_that_goes_on_importing_is_left_alone` |
| Hostile and truncated archives | `an_archive_that_is_not_usable_changes_nothing`; `ferrum-config` `archive` tests (WP-04) |
| What an archive can run or loosen is said first (`docs/10` §1) | `ferrum-app` `transfer/concerns/tests.rs`; `ferrum-ui` `the_review_names_what_can_run_or_loosens_a_protection`, `page_down_shows_every_line_of_the_review` |
| Confirmation, cancel, keyboard only | `ferrum-ui` `a_replace_names_what_is_lost_and_starts_on_cancel`, `leaving_drops_what_was_unpacked_but_never_a_running_import`, `the_keyboard_alone_chooses_the_contents_and_exports` |

PROVISIONAL (the spec does not say; `docs/14` §2 Q-30 has the constants):
- What an import replaces is kept in `backup-<id>-config` and `backup-<id>-data`, beside the files,
  and never deleted by Ferrum. What was changed before an import is undone goes to
  `changed-<id>-config` and `changed-<id>-data`; a directory (`projects`, `themes`) goes whole.
- The chords `Ctrl+Shift+X` / `Cmd+Shift+E` and `Ctrl+Shift+I` / `Cmd+Shift+I`.
- A merge keeps what is here on a conflict and asks for no confirmation; a replace takes only what
  the archive holds and asks, *Cancel* focused.
- Imported settings apply to new sessions and to the window at once (since WP-13).
- Imported sessions start as new shells under their old text; programs are not restarted. A
  full-screen program's screen is not exported, its history is.
- A folder that does not exist yet is allowed, with a hint.

Evidence (Apple M2, macOS, debug builds, 2026-12-22, on the final WP-12 stack, with other builds and
a soak test on this Mac): commit by commit, fmt and clippy (`-D warnings`) passed on all eight and
nextest on the first seven (1246 to 1333 tests); on the last one, which changes documents only,
`final_output_survives_fast_exit` of the PTY contract failed (1332 of 1333) and passed alone. At
the tip every other check passed, and nextest but for `ferrum-daemon`
`a_flooding_session_does_not_delay_the_other_nineteen` (1332 of 1333): p99 30.4 ms while flooding,
gate 10 ms, with 7.5 ms before the flood and the flood at 12.6 MiB/s, a sixth of its usual speed,
so the whole machine was slow (1-minute load up to 27). A later
run of every check at the tip passed whole (1333 tests).

That test alone at the tip, 1-minute load under 8 but falling from 20 (5-minute load 14 to 20): p99
while flooding 32.9, 30.7, 0.58, 0.49 and 1.01 ms, so **2 of 5 over the gate**, both with a quiet
p99 of 17 to 18 ms before the flood. In 21 alternating pairs right after, WP-12 without this work
against the tip: median 0.52 and 0.44 ms, highest 70.0 and 12.6 ms, over the gate 2 and 1 times. So
the misses are there without this work too; what stalls the machine was not found.

Longest slice of an import of 1,024 projects and 512 histories, measured before the rebase on WP-12
at load about 7: merge 24 to 35 ms, replace 19 to 26 ms, cancelled 20 to 24 ms (131 to 138 ms
before the moves were steps). One run beside other tests had a slice of 66 ms.

Linux (Docker, `rust:1-bookworm`, aarch64, as a normal user): all tests of `ferrum-config` and
`ferrum-proto`, all unit tests of `ferrum-daemon` and `ferrum-ui`, and the transfer and `ipc` tests
of `ferrum-app`, `ferrum-project` and `ferrum-daemon` passed.

Open items / not verified:
- Memory, latency and binary size are not measured on this stack: `cargo xtask memcheck` and
  `latency` were not run. The code adds nothing to an idle window or daemon but the two commands.
- Windows: built and run by CI only. The native pickers and the cross-OS import are MV-14-1 to
  MV-14-7, on Linux too. A full disk is tested as a write that fails, not on a full volume.
- The crash tests of the repository write the files each step leaves, they do not kill processes; a
  power cut is not tested.
- A daemon still at an import after 5 s keeps the settings of that import pending: the start goes on
  with them, leaves the staged files, and the next start or import ends it. The daemon cancels
  within a slice, so this needs a disk that hangs.
- An import undone at a start is noted in the log only: no dialog says that something was kept.
- A daemon that the window starts again while the helper is still undoing the settings may have
  read the imported ones: it keeps them for new sessions until it starts again.
- The swaps a crash left are undone by the next import in one slice, not in steps.
- A search gives way to the other jobs of the worker for 16 ms at a time (`worker/searching.rs`); it
  was one full queue of them, and an import and a reflow, each queued again while the other ran,
  kept a search from going on.

Next: WP-13 settings.

## WP-12 Search, prompt navigation, shell integration (stacked PRs: proto → daemon search → daemon cwd → render → config → ui search → ui scrollbar and prompts → app → pty → daemon test → ci → docs)

Done: protocol 1.5 (`Find`/`Matches`, `ListPrompts`/`Prompts`, `RefreshCwd`; the 1.0–1.4 bytes
unchanged, a 1.5 daemon answers them only to 1.5 clients). `ferrum-daemon`: matches by stable
lines, the newest 1 024 kept, an invalid expression told from no match, the alternate screen
searched alone; the prompts listed on the worker from the line flags `ferrum-vt` already sets (no
memory of their own); the cwd asked of the system on attach, focus and title change when the shell
sends no OSC 7 (Linux, `docs/11` §2). `ferrum-ui`: the search bar, match tints, the overlay
scrollbar with match and prompt marks, prompt jumps, the *scroll to bottom* chip. `ferrum-app`:
the wiring and one wake-up each for the search refresh, the scrollbars' marks and their end. The
shell scripts keep the user's hooks, prompt, key bindings and exit status (bash and PowerShell hid the status,
PowerShell replaced the user's Enter binding, bash dropped a list `PROMPT_COMMAND`, an empty line
marked the end of a command). In bash the marks are expansions of `PS1`, so a `DEBUG` or `ERR` trap,
`set -e`, `PIPESTATUS`, an exported `PROMPT_COMMAND` and bash-preexec behave as without Ferrum; zsh
never changes `PS1`, so powerlevel10k has its marks. Ctrl+L keeps the prompt's mark in every shell.
A search gives way to the worker's other jobs every 4 ms, for about 16 ms at a time, and goes on
where it was, so it ends also while two sessions are resized all the time; it matches an
expression that is large for its text byte by byte, so nothing waits for it.

Exit clauses of `docs/12` WP-12:

| Clause | Covered by |
|---|---|
| Search bench at most 15 ms (`docs/03` §4) | `ferrum-daemon` `benches/search.rs`, measured below |
| Scripts tested in CI per shell | `ferrum-testkit` `tests/shell_integration/`; the `test` job installs zsh and fish on Linux, checks bash-preexec and powerlevel10k out at fixed commits, and `FERRUM_TEST_SHELLS` makes a missing shell a failure |
| Search (`FR-TERM-015`) | `ferrum-daemon` `search/tests.rs`, `server/tests/finding.rs`; `ferrum-ui` `terminal/view/find/tests.rs`, `window/search_tests.rs`; manual MV-12-1, MV-12-2 |
| Scrollbar (`docs/09` §5) | `ferrum-ui` `terminal/view/scrollbar/tests.rs`, `window/scrollbar_tests.rs`; manual MV-12-3 |
| Prompts (`FR-TERM-009`) | `ferrum-daemon` `prompts/tests.rs` (scroll, eviction, seal, reflow, alternate screen, a flood); `ferrum-ui` `terminal/view/prompts/tests.rs`; manual MV-12-4 |
| Shell integration opt-out (`FR-SESS-005`) | `ferrum-daemon` `session/spawn.rs` `a_profile_can_turn_shell_integration_off`; manual MV-12-5 |
| cwd (`FR-SESS-008`, `docs/11` §2) | `ferrum-daemon` `server/tests/cwd.rs`, `ferrum-testkit` `tests/foreground_cwd.rs` (Linux), `ferrum-app` `app/projects/tests/search.rs`; manual MV-12-6 |

Measured on the maintainer's Mac (Apple M2) on 2026-12-22:

| Measurement | Result |
|---|---|
| Search of 10 000 lines, literal (`cargo bench`, 3 runs; 1-minute load at start 4.79, 5.01, 4.59) | 7.25 / 7.23 / 7.23 ms |
| Search of 10 000 lines, regular expression (same runs) | 6.26 / 6.33 / 6.26 ms |
| From a cancel to the end of the search, one line of 240 KB, release build, 21 cancels per query of `search/tests.rs` `slow_queries` (load 4.7 to 5.4) | at most 1.9 ms (`\w{8}z\|a`); `(a?a?b?){2000}c` at most 0.05 ms, it was 436 ms |
| Longest look of `regex`, which nothing interrupts (7 expression shapes over random text, at the limit `REGEX_LOOK`; load 7.7) | 11 ms |
| A reflow's wait for its result while another session searches `.*z\|a` in a line of 240 KB, 4 runs (load 5.9 to 6.3 at the start) | reflows in one session: at most 12 / 8 / 9 / 10 ms with its own work (about 1 400 in a row, and the search ends after 7.1 to 8.1 s); in two sessions at once: at most 30 / 20 / 12 / 17 ms (about 6 600 in each, 27 to 30 s); before, the whole search: 5.6 / 5.9 / 5.4 s |
| `cargo xtask memcheck` (`AC-MEM-01`), M2, release, `phys_footprint`, 3 runs (load 7.95 / 7.09 / 6.55), before the last review fixes (`wp12-squashed`) | UI 28.10 / 28.38 / 28.84 MB, daemon 12.71 / 12.09 / 12.47 MB, combined 40.81 / 40.47 / 41.31 MB; gate 50 MB |
| Release binaries (`NFR-SIZE-01`) on the final tip (on `wp12-squashed`: 4 092 864 and 2 777 184 bytes) | `ferrum` 4 092 864 bytes, `ferrumd` 2 793 728 bytes |
| Latency (`cargo xtask latency --against`) | the CI job compares it with the base on the three systems |
| An open search (`ferrum-ui` `tests/alloc_selection.rs`, `dhat`) | 0 allocations over 100 rounds of 3 frames |

PROVISIONAL:
- Shortcuts with no chord in `docs/09` §7 (`FR-UI-014` asks for one), by its rule `Ctrl+Shift+…` on
  Linux and Windows: `find_next`/`find_previous` `Ctrl+Shift+F3`/`F2` (`Cmd+G`/`Cmd+Shift+G`),
  `find_case` `Ctrl+Shift+A` (`Cmd+Opt+C`), `find_regex` `Ctrl+Shift+R` (`Cmd+Opt+R`),
  `scroll_to_bottom` `Ctrl+Shift+M` (`Cmd+End`). With nothing to act on, the key goes to the
  program. A test checks that no two defaults collide on any platform.
- `Enter` and *Find next* go to older matches, `Shift+Enter` and *Find previous* to newer ones,
  wrapping; the count starts at the newest. The bar keeps the keyboard until `Esc`, its close button or the focus of
  another pane; the toggles are kept between searches.
- A prompt jump puts the prompt on the first row; past the newest it returns to the live screen.
- The scrollbar shows on hover over the padding right of the text; while it is shown its prompt marks
  are read again after output or a new screen, at most every `terminal.search_refresh_ms`.
- `OSC 7` on Windows gives a session only a directory of a drive (`C:/…`): shares, devices and
  percent-encoded forms of them are refused and the session keeps the directory it had
  (`ferrum-daemon` `cwd.rs`), so `OSC 7` never names another computer (`docs/10` §3 item 6);
  a drive letter the user mapped to a share still works. This answers the question of WP-11 below.

Open items / not verified:
- Shells that ran here: bash 3.2.57 and zsh 5.9 on macOS; in a Debian 12 container (Linux arm64) bash
  4.4.18, 5.0 and 5.2.15, zsh 5.9, fish 3.6.0 and PowerShell 7.5.4; in an Ubuntu 26.04 container
  (the system of `ubuntu-latest`, here arm64) bash 5.3.9, zsh 5.9, fish 4.2.1 and PowerShell 7.5.4;
  both with bash-preexec `5ae4758` and the real powerlevel10k `00919c4`. Not run: Windows PowerShell
  5.1 and `pwsh` on Windows (CI runs both).
- bash 5.3 draws a prompt with non-ASCII text twice when it ends in an invisible sequence, so the end
  mark goes before the prompt's last space; the limits left are in `assets/shell-integration/README.md`.
- The Linux cwd fallback ran in that container. macOS and Windows have none
  (`docs/11` lists it for Linux only): there, a shell without OSC 7 keeps its first directory.
- Before bash 4.4 an empty line marks an exit status; without `promptvars` bash reports none. With a
  `DEBUG` trap of the user and a theme that sets `PS1` at every prompt, bash reports only the prompt
  and the directory (and Ctrl+L takes that mark away); with `functrace` on top, nothing.
- A widget of the user on Ctrl+L in zsh that clears the screen without the word `clear` in its code
  takes the mark away.
- In a logical line of more than 64 KiB a match longer than 4 KiB that crosses a window's edge can be
  missed or cut, and one longer than 64 KiB always is. The user is not told (`docs/user` says it).
- While a search runs, a search in another session waits for its end; every other job does not.
- `assets/terminfo` is still empty; its README named WP-12, `docs/12` does not.
- The squashed commits each pass fmt and clippy (`-D warnings`), and the last one nextest (1 228 tests).

Next: WP-13 settings UI, themes, keybindings.

## WP-11 Selection, clipboard, drag and drop, images (stacked PRs: vt → proto → daemon → platform → config → ui paste and quoting → ui links → ui selection → ui window → app → docs)

Done: protocol 1.4 (`ScreenTop`, `SelectStable`, `Selection`, `CopySelection`/`SelectionText`, OSC 52's
`Clipboard` and `ClipboardReply`, the mark of a soft-wrapped row; the 1.0–1.3 bytes unchanged, the old `Select` still ignored, a 1.4 daemon sends the new messages only to 1.4
clients). `ferrum-vt`: words by `terminal.word_characters`, a copy cut at a byte cap. `ferrum-daemon`:
each client's selection of a session in stable line numbers (word and line extension, rectangles;
ended by a resize or a change of screen), its cells sent after the frame they belong to, its text
on request (cut at 1 MB); the latest OSC 52 write and read of each clipboard in a turn go to 1.4
clients, one read per clipboard waits for the user's answer; the output of all clients together stays within the 2 MiB reserve, copies giving way first; clips removed once a day old by the wall clock, also after a sleep, all at exit (the daemon does it for every UI); `ferrumd` links with
`-dead_strip_dylibs` on macOS (the release binary loads `libSystem` only). `ferrum-platform`:
`Clipboard` (`arboard` on macOS and Windows; on Linux X11 and Wayland connections served on the
IPC thread, Q-50; text, images, the Linux primary selection), clips saved owner-only as PNG,
`Launcher` (URLs and the editor as argv arrays), `XQueryPointer` at an X11 drop (Q-46 option A).
`ferrum-config`: `terminal.auto_scroll_ms`, `terminal.right_click`. `ferrum-ui`: the paste policy
(bracketed and sanitized; confirmations for multi-line plain pastes and over 1 MB; refused over
`terminal.paste_limit_mb`) and shell quoting (POSIX, fish, PowerShell, cmd; controls percent-escaped); links (OSC 8,
URLs, `path:line[:col]`) under the pointer, shown in the status bar and underlined with Ctrl/Cmd;
selection by cells, words, lines and rectangles, Shift-extend, auto-scroll only while a drag is
past an edge; *Copy*/*Paste* (also in
the text inputs), smart copy, Ctrl+V on Windows, *Open link* by keyboard, copy-on-select, primary selection and middle-click
(Linux), right-click (Windows); OSC 52 by policy with a notice or an *ask* dialog; files dropped on
a pane. `ferrum-app`: the chores on the IPC thread (clipboard, clips, launching), the protocol
messages, drops quoted per the session's shell.

Exit clauses of `docs/12` WP-11 (`AC-UI-02`, `AC-SEC-01` for paste, OSC 52 and hyperlinks):

| Clause | Covered by |
|---|---|
| `AC-UI-02` drop file → quoted path (per shell), unit | `ferrum-ui` `quote.rs` `each_shell_gets_its_own_quoting`, `a_crafted_name_cannot_leave_the_quotes`, `paths_are_separated_by_spaces_and_shells_are_known_by_name`; `window/clipboard_tests/` `files_dropped_on_a_pane_are_pasted_into_it`; `ferrum-app` `app/projects/tests/clipboard.rs` `auto_scroll_arms_one_wake_up_and_shells_come_from_profiles`; manual MV-11-5 |
| `AC-UI-02` paste image → path | `ferrum-platform` `clips.rs` `an_image_is_saved_as_a_png_named_after_the_time`, `only_clips_are_removed_and_the_next_expiry_is_told`; `ferrum-app` `ipc/desk.rs` `an_image_is_saved_and_its_path_pasted_and_text_comes_as_text`; manual MV-11-6 |
| `AC-SEC-01` paste (`docs/10` §3 item 2) | `ferrum-ui` `paste.rs` `a_bracketed_paste_drops_the_end_marker_and_controls`, `multi_line_plain_pastes_ask_and_bracketed_ones_do_not`, `large_pastes_ask_with_their_size_and_huge_ones_are_refused`; `window/clipboard_tests/` `pastes_follow_the_policy`; manual MV-11-4 |
| `AC-SEC-01` dropped/pasted paths (item 5) | `quote.rs` `control_characters_are_percent_escaped`, `a_crafted_name_cannot_leave_the_quotes` |
| `AC-SEC-01` OSC 52 (item 4) | `ferrum-daemon` `tests/clipboard.rs` `osc_52_reaches_the_client_and_an_allowed_read_is_answered`, `a_1_3_client_gets_no_selection_and_no_clipboard_request`, `session/sink.rs` `the_latest_osc_52_write_and_read_of_each_clipboard_are_kept`, `server/tests/osc52.rs` tests; `ferrum-ui` `window/clipboard_tests/` `osc_52_follows_the_policy`; `ferrum-app` `app/projects/tests/clipboard.rs` `an_allowed_clipboard_read_answers_the_program`; `ferrum-proto` `tests/frame_budget.rs` (1 MB fits a frame); manual MV-11-7 |
| `AC-SEC-01` hyperlinks (items 6, 7) | `ferrum-app` `app/clipboard/links.rs` `only_allowed_schemes_and_local_files_open`, `a_file_url_never_reaches_another_computer`, `the_editor_template_is_filled_into_an_argv_array`; `ferrum-daemon` `server/tests/wrapping.rs`; `ferrum-ui` `window/clipboard_tests/` `links_show_on_hover_and_open_on_ctrl_click`, `link_pick.rs` tests, `terminal/view/tests.rs` `the_link_under_the_pointer_is_found_and_underlined_with_the_key_held`, `terminal/links/tests.rs`, `terminal/view/hover_tests.rs` `a_link_over_wrapped_rows_is_one_link`; `ferrum-platform` `launch.rs` `programs_run_as_argv_and_are_reaped`; manual MV-11-8 |
| Selection modes + auto-scroll (`FR-TERM-014`) | `ferrum-vt` `tests/selection.rs`; `ferrum-daemon` `selection.rs` tests, `tests/clipboard.rs` `a_selection_is_painted_back_and_copied`; `ferrum-ui` `terminal/view/select_tests.rs`, `window/clipboard_tests/` `the_mouse_selects_by_cells_words_lines_and_rectangles`, `dragging_past_an_edge_auto_scrolls_only_while_the_drag_lasts`, `a_program_tracking_the_mouse_gets_the_clicks_unless_shift_is_held`; `tests/alloc_selection.rs` (`dhat`); manual MV-11-1 |
| Copy/paste policies (`FR-UI-009`) | `window/clipboard_tests/` `copy_paste_and_the_selection_from_the_daemon`, `smart_copy_copies_with_a_selection_and_its_repeats_do_nothing`, `ctrl_v_pastes_on_windows_only`, `every_text_input_copies_cuts_and_pastes_one_line`, `the_platform_clipboard_buttons`; `ferrum-app` `a_copy_goes_through_the_daemon_to_the_clipboard`, `a_1_3_daemon_is_asked_for_no_copy`; manual MV-11-2, MV-11-3 |
| Clips removed after 24 h (`docs/09` §5) | `ferrum-platform` `clips.rs`, `wake_timer.rs` tests; `ferrum-daemon` `server/tests/clips.rs`, `tests/clipboard.rs` `clips_are_removed_when_the_daemon_starts_and_exits`, `clips_are_removed_where_a_later_ui_saves_them`; manual MV-11-11 |
| Output reserve (`docs/03` §2) | `ferrum-daemon` `client/tests.rs` `the_output_of_three_slow_clients_never_passes_the_reserve`, `waiting_copies_give_their_room_to_ordinary_output` |
| Manual checklist | `docs/manual-verification.md` MV-11-1 to MV-11-11 |

Measured on the maintainer's Mac (Apple M2, release builds) on 2026-12-16, each run started at a
1-minute load under 8, runs alternating between this stack's tip and its base `2b09314` (the WP-10
stack's tip):

| Measurement | WP-11 | Base `2b09314` |
|---|---|---|
| Selection paths (`ferrum-ui` `tests/alloc_selection.rs`, `dhat`) | 0 allocations over 100 frames of a selection drag (painted) and 100 frames of the pointer over text | — |
| `alloc_frame`, `alloc_sidebar`, `alloc_panes` | 0 | 0 |
| `cargo xtask memcheck` (`AC-MEM-01`, `phys_footprint`, 3 alternating pairs; load at start) | UI 23.05 / 28.48 / 28.48 MB, daemon 12.24 / 12.29 / 12.35 MB, combined 35.29 / 40.76 / 40.83 MB (load 3.7, 8.0, 5.7) | UI 28.56 / 28.56 / 23.23 MB, daemon 12.98 / 12.85 / 12.98 MB, combined 41.54 / 41.40 / 36.21 MB (load 5.7, 6.7, 4.7) |
| UI process base (`UI-BASE`, excluding surface and glyphs) | 14.57 / 14.57 / 14.53 MB | 14.62 / 14.50 / 14.44 MB |
| `cargo xtask memcheck --daemon-only` | 10.98 MB (load 3.0) | 11.57 MB (load 2.7) |
| `cargo xtask latency --against 2b09314` (6 alternating pairs, 300 keys; load 2.7 at start, 4.2 at the end) | p50 0.527–0.600 ms, p99 1.42–4.01 ms | p50 0.495–0.597 ms, p99 2.81–4.86 ms |
| Pooled ratios WP-11 / base (95 % lower bound) | p50 1.021 (0.976), p99 1.001 (0.908): not regressed (Q-45) | — |
| Release `ferrum` / `ferrumd` (macOS arm64, `NFR-SIZE-01`) | 3.98 MB / 2.48 MB | 3.46 MB / 2.46 MB |

Every run is under the 50 MB gate and the 4 ms / 10 ms targets. The daemon is about 0.6 MB lower:
`-dead_strip_dylibs` drops the frameworks `ferrum-platform` links for the UI (it now loads
`libSystem` only). The UI's two levels (23 and 28 MB) are the presenter's second surface counted or
not at the sample, as before (Q-49). `ferrum` grew 0.5 MB with `arboard` and `image` (`docs/07`).
Per-commit clippy (`-D warnings`) passed on every commit; nextest passed on every commit (924 to 972
tests), two runs aside: during the first per-commit pass (1-minute load about 19, the gates of all
commits running back to back) `ferrum-platform::present`
`a_surface_the_compositor_reads_is_never_painted` failed once at the `ferrum-vt` commit and once at
the `ferrum-config` commit, and once more in six full runs at the tip while a release build loaded
the Mac; it passed 40 of 40 runs alone at load 4–5 and every rerun of those commits. That test and
the presenter are the memory work item's (#144), not changed here. `cargo xtask check` passed at the
tip and the MSRV 1.97 `cargo check --workspace --all-targets --locked` passed.

Measured again on 2026-12-22 on the same Mac, after the audit's fixes and the rebase on `main`
(`16480f8`), each run started at a 1-minute load under 8:

| Measurement | WP-11 | `main` |
|---|---|---|
| `AC-MEM-01` (`memcheck_ui`, `phys_footprint`, 3 runs; load 7.3, 6.9, 6.1) | UI 28.28 / 28.26 / 28.28 MB, daemon 12.86 / 12.71 / 12.57 MB, combined 41.14 / 40.98 / 40.85 MB | — |
| `NFR-PERF-04` (`flood.rs`, 6 alternating pairs, test profile, load 4.8–6.6), p99 with one session flooding | 0.27 / 0.30 / 0.32 / 0.74 / 1.44 / 0.29 ms | 0.32 / 0.43 / 0.33 / 1.62 / 2.05 / 0.28 ms |
| Release `ferrum` / `ferrumd` (macOS arm64) | 4.06 MB / 2.74 MB | — |

`flood.rs` failed once (p99 16.4 ms) in a full test run at a 1-minute load of about 35 and passes in
every run above. The gates pass at the tip: 1125 tests, and the MSRV 1.97 check. `cargo xtask
latency` was not run again here; the CI job compares it with the base on the three systems.

Open items / not verified:
- Q-50 (decided 2026-12-16, built): on Linux the clipboard is served by events on the IPC thread
  (`x11rb`; the data-control protocols), no dependency starts a thread. Verified in a Debian 12
  container (aarch64): `ferrum-platform` `tests/clipboard.rs` under Xvfb and under headless Sway
  1.7 (`wlr-data-control`), and by hand with `xclip` and `wl-clipboard` (text, 3 MB, PNG, a stopped
  owner). Not verified: `ext-data-control-v1` and the XWayland fallback on a real compositor
  (MV-11-3, MV-11-9). `x11rb` 0.14 is a second version beside `winit`'s 0.13 (`docs/07`).
- Q-51 (decided): smart copy is Ctrl+C only, a setting on every OS; Ctrl+V pastes on Windows only.
- Q-54 (decided 2026-12-22): links open by keyboard with *Open link*; selecting stays mouse-only.
- `quote.rs` `a_real_cmd_passes_the_names_unchanged` runs a real `cmd` in CI only. A name with `!`
  loses it in a `cmd /v:on` session (delayed expansion, off by default); nothing is expanded.
- A URL or path over soft-wrapped rows is one link (the row's 1.4 wrap mark), over at most 32 rows.
  One that is longer, or that goes on below the rows shown, is no link rather than a cut one; the
  part left of one whose start is scrolled out above may still read as a link of its own, and a
  double-width character that did not fit the end of a row ends the link.
- Question for the maintainer: on Windows `OSC 7` can give a session a directory on another computer
  (`//host/share`), and a clicked relative `x.rs:3` would then open there (network access and the
  user's credentials). `docs/10` §3 item 6 refuses other computers for `file:` URLs only. Answered by
  WP-12: `OSC 7` there gives only a directory of a drive.
- A folder picker that answers after its new-project dialog was closed and another opened fills the
  new one (from WP-09; not changed here).
- The macOS and Windows clipboards, file managers, X11 and Wayland behavior are MV-11-1 to MV-11-10.
- Against a 1.3 daemon there is no selection (it tells no line numbers) and OSC 52 requests are dropped
  as before.
- The clips' wake-up after a real sleep is MV-11-11: a test cannot put the computer to sleep. On
  Windows the timer is waited for on a `pty-exit` thread (Q-33), started for it when no session
  runs. A clock set back delays a clip's removal by at most the time to the next sweep plus a day.
- Windows: ConPTY does not pass a program's OSC 52 read on to the terminal (measured on the
  windows-latest runner, run 49742994118; writes do pass), so the *ask* dialog never comes up
  there; `tests/clipboard.rs` asserts the read is not seen on Windows and answered elsewhere.
- `ferrum-platform::present` `a_surface_the_compositor_reads_is_never_painted` fails now and then
  under heavy load (above); not investigated further here.

Next: WP-12 search, prompt navigation, shell integration.

## WP-10 Splits and layouts (stacked PRs: project → config → ui table → ui geometry → ui panes → ui split → ui dividers and keys → ui drop → app → docs)

Done: `ferrum-project` edits a layout and keeps it valid (one pane per session, ratios 1–999,
depth ≤ 32): split a pane before/after with half the space (refused past the cap), replace the
session a pane shows, swap, take a pane out (moved from the daemon), set the ratio of split N in
pre-order, equalize (every pane of a same-axis run gets the same share). `ferrum-config` (Q-30):
`window.pane_resize_cells` (1, 1–50), `window.drop_edge_percent` (25 %, 10–45),
`appearance.chrome.shake_offset` (4 px, 1–16) and `appearance.chrome.shake_ms` (120 ms, 30–120,
the `docs/09` §10 limit). `ferrum-ui`: the command table moved to `action/table.rs`; the pure pane
geometry is `layout::panes` (1 px divider, 4 px hit area, 10 × 3-cell minimum, `docs/09` §4); the
terminal area shows the shown project's split tree, one `TerminalView` per pane, attached at its
grid size and detached when it leaves the layout or a zoom hides it (its rows dropped, `docs/03`
§3 rule 2); messages reach their session's pane, keys the focused one, focus-in/out only to the
focused pane of a focused window. A click or *Focus pane* moves the focus; a focus change to
another pane ends a zoom; *Split right/down* asks for a session or, when the pane cannot hold two,
shakes the border inside the padding (never over the text; with no padding the border shows the
danger color for the shake's steps; one wake-up a step, none after) or, with animations off or
reduced motion, shows a static danger border until the next input; a
divider shows the accent when hovered or dragged (not under an overlay), a drag previews the ratio
and stores it on release, two clicks that did not move it equalize; keyboard resize (stored once
when the key is released), equalize, zoom (the sidebar stays), swap with the previous/next pane,
move the focused pane beside a neighbour (the keyboard form of the edge-zone drop); a sidebar
session dragged over a pane outlines the half (within `drop_edge_percent` of an edge) or the whole
pane (center: swap) it lands on, and an overlay opened during the drag cancels it. `ferrum-daemon`:
every `SaveLayout` is answered (announced when stored, sent back to its sender with the stored
layout when refused; one over the rate limit waits its turn since `joins-fix`); its layout wire conversions are public.
`ferrum-app`: the projects' layouts from the daemon's state and `LayoutEvent`s; a save shows at
once and stays in flight until answered, the echo of an older save is skipped while a newer one is
in flight, an answer matching no save (a refusal, another client) wins; the window's pane actions
as protocol 1.0 messages (`SaveLayout`; a split's `CreateSession` then the new session beside the
pane; a dropped or moved pane beside or in place of its target, another project's session moved in
first with `MoveSession`; the quick switch's *open in split* in any project); a focused session the
layout does not show takes the focused pane's place (`docs/09` §2); with
`projects.restore_last_layout` off every project opens on one pane in that launch, its stored
layout untouched until the window edits it (a reconnect changes nothing); the shake's one-shot
wake-ups, armed through the app's dispatch and kept across a disconnect so a shake always ends. No new protocol message.

PROVISIONAL (no chord in `docs/09` §7; `FR-UI-014` asks for one), chosen by the §7 principle
(`Ctrl+Shift+…` on Linux/Windows, never a `Ctrl+Alt` chord, which is AltGr there; `Cmd` on
macOS): `resize_pane_left`/`_right` `Ctrl+Shift+Left/Right` and `resize_pane_up`/`_down`
`Ctrl+Shift+Home/End` (`Ctrl+Shift+Up/Down` are prompt navigation) — `Ctrl+Cmd+Shift+arrows` on
macOS; `equalize_panes` `Ctrl+Shift+G` (`Ctrl+Cmd+Shift+E`); `swap_pane_previous`/`_next`
`Ctrl+Shift+PageUp/PageDown` (`Ctrl+Cmd+Left/Right`); `move_pane_left`/`_down`/`_up`/`_right`
`Ctrl+Shift+H/J/K/L` (`Ctrl+Cmd+H/J/K/L`). All rebindable in `keybindings.toml` and listed for the
command palette.

Exit clauses of `docs/12` WP-10 ("layout round-trip tests; manual checklist") and the clauses WP-09
left to it:

| Clause | Covered by |
|---|---|
| Layout round trip (daemon, restart) | `ferrum-daemon` `tests/projects_files.rs` `an_edited_layout_round_trips_through_the_daemon_and_a_restart`; `tests/projects.rs` `a_refused_layout_is_answered_with_the_stored_one` |
| Layout round trip (model, file format) | `ferrum-project` `layout/edit/tests.rs` (edits keep the tree valid; an edited tree round-trips through TOML) |
| Layout round trip (UI ↔ daemon) | `ferrum-app` `app/projects/tests/panes.rs`, every test on protocol 1.0 and on 1.3: splits, drops, a replaced pane, the daemon's `LayoutEvent`, stale echoes and a refusal, `restore_last_layout` across a reconnect |
| `AC-UI-01` split | `ferrum-ui` `window/pane_tests.rs` `a_split_asks_for_a_session_or_shakes_below_ten_by_three_cells`; `window/pane_flow_tests.rs` (the text kept during the shake, the shake without padding, transitions off); `ferrum-app` `a_split_creates_a_session_and_stores_it_beside_the_pane`, `tests/animate.rs` (the wake-ups through `App::dispatch` and `step_animation`, across a disconnect) |
| `AC-UI-01` resize | `window/pane_tests.rs` `dragging_a_divider_resizes_and_a_double_click_equalizes`, `the_keyboard_resizes_by_cells_and_equalizes`; `window/pane_flow_tests.rs` `a_drag_then_a_click_is_not_a_double_click`, `a_held_resize_key_stores_once_when_let_go`; `layout/panes/tests.rs` `a_divider_moves_within_the_least_sizes_of_both_sides` |
| `AC-UI-01` zoom | `window/pane_tests.rs` `zoom_fills_the_area_and_toggles_back`; `window/pane_zoom_tests.rs` (the zoom ends on each focus path, hidden panes detached); `layout/panes/tests.rs` `a_zoomed_pane_fills_the_area_alone` |
| Move a pane by DnD | `window/pane_tests.rs` `a_session_dragged_onto_a_pane_lands_in_the_zone_under_the_pointer`, `window/pane_drop.rs`, `window/pane_flow_tests.rs` `an_overlay_opened_during_a_drag_over_a_pane_drops_nothing`, `a_pane_moves_beside_a_neighbour_from_the_keyboard`; `ferrum-app` `a_dropped_session_lands_beside_or_in_place_of_the_pane`, `a_session_of_another_project_moves_in_before_it_is_placed` |
| Keyboard navigation | `layout/panes/tests.rs` `the_neighbor_is_the_nearest_pane_that_way`; `window/pane_tests.rs` `every_pane_is_attached_and_a_click_or_the_arrows_move_the_focus`, `swapping_moves_the_focused_pane`, `q_40_and_every_default_chord_follow_docs_09_section_7` |
| Manual checklist | `docs/manual-verification.md` MV-10-1 to MV-10-6 |

Measured on the maintainer's Mac (Apple M2, release builds) on 2026-12-16, each run started only
with the 1-minute load under 8 (the Mac is shared with other agents), runs alternating between
this stack's tip `c46f3df` and its base `2c9a7be` (`main` after the memory work item, #144–#147):

| Measurement | WP-10 | Base `2c9a7be` |
|---|---|---|
| Pane paths (`ferrum-ui` `tests/alloc_panes.rs`, `dhat`) | 0 allocations over 100 frames each of a divider drag, focus changes, divider hover, a session dragged between drop zones and the refused-split shake | — |
| Steady-state and sidebar frames (`tests/alloc_frame.rs`, `tests/alloc_sidebar.rs`) | 0 allocations | 0 |
| `cargo xtask memcheck` (`AC-MEM-01`, `phys_footprint`, 3 alternating pairs) | UI 29.02 / 23.84 / 23.71 MB, daemon 12.67 / 12.94 / 13.50 MB, combined 41.68 / 36.78 / 37.21 MB | UI 29.02 / 28.85 / 23.81 MB, daemon 12.42 / 12.14 / 12.71 MB, combined 41.44 / 40.99 / 36.52 MB |
| UI process base (`UI-BASE`, base excluding surface and glyphs) | 14.67 / 14.60 / 14.68 MB | 14.62 / 14.60 / 14.63 MB |
| `cargo xtask memcheck --daemon-only` | 11.55 MB | 11.57 MB |
| `cargo xtask latency --against 2c9a7be` (6 alternating pairs, 300 keys each) | p50 0.50–0.53 ms, p99 0.95–5.12 ms | p50 0.33–0.52 ms, p99 1.18–2.29 ms |
| Paired latency ratios WP-10 / base (pooled; 95 % lower bound) | p50 1.053 (1.000), p99 0.999 (0.669): not regressed (the lower bounds are under 1.10, Q-45) | — |
| Release `ferrum` / `ferrumd` (macOS arm64, `NFR-SIZE-01`) | 3.46 MB / 2.46 MB | — |

Every run is under the 50 MB gate (`AC-MEM-01`) and the 4 ms / 10 ms latency targets. The scenario
shows one session without a stored layout, so it runs the one-pane path; the panes' own per-frame
cost is the `dhat` line above. A first set of pairs was discarded: two measurement scripts ran at
once by mistake and shared the Mac. Per-commit clippy (`-D warnings`) and nextest passed on every
commit of the stack after the rebase on `2c9a7be` (884 to 922 tests), `cargo xtask check` passed at
the tip (922 tests) and the MSRV 1.97 `cargo check --workspace --all-targets --locked` passed.

Open items / not verified:
- What a person must see in a window (the shake, the divider's hover look, drops from the
  sidebar, HiDPI hit areas) is MV-10-1 to MV-10-6 (`docs/manual-verification.md`).
- The optional pane header (`docs/09` §1 "(optional) pane header per split") is not built, so its
  grip is not a drag source; panes move by dragging their sidebar item (`docs/09` §4 "or its
  sidebar item") or from the keyboard (`move_pane_*`, `swap_pane_*`).
- Zoom is the window's state, not stored with the layout (`docs/09` §4 persists the layout).
- A daemon older than WP-10 does not answer a refused save; against one, the window keeps its own
  layout until the daemon's next `LayoutEvent`.

Next: WP-11 selection, clipboard, drag and drop, images.

## Fix: nightly soak and Miri jobs (branch `fix/nightly-soak-miri`)

The nightly soak, `ferrum-ui` Miri and `ferrum-render` Miri jobs failed on every run since WP-08
merged (2026-12-15).

- **Soak (`AC-MEM-05`)**: `softbuffer` 0.4.8 leaks 8 bytes per frame presented on X11 (a dropped
  `x11rb` cookie). The X11 presenter renews its context every 8 192 frames.
- **Soak coverage**: the UI's script stopped in its second round, because a session left and shown
  again before the next layout was attached and then detached. Detachments now go out first.
- **Miri `ferrum-ui`**: all 62 leaks came from one test helper; six tests that draw `tiny-skia`
  tiles are skipped under Miri, as in `ferrum-render`. 156 passed, 6 ignored
  in 44 minutes (nightly run 51232409177). Three earlier runs were cancelled at the 60-minute
  limit, and with WP-11's tests it was again (run 51243069497). The job now runs the tests
  with nextest, one process each on every core, the three longest first; one test of the real clock
  is skipped under Miri. 235 passed, 7 skipped in 45 minutes (run 51252811894, before the order).
- **Miri `ferrum-render`**: one more test on mapped fonts is skipped. 95 passed, 15 ignored.

Measured in a Linux container (arm64, Debian 12, Xvfb 1920×1080, Docker on an Apple M2 shared with
other agents), growth of the anonymous memory, swapped pages included:

| Run | UI | Daemon |
|---|---|---|
| Before, 7 minutes, from 60 s (the test fails) | 10.6 MB/h | -0.4 MB/h |
| After, 60 minutes, from 600 s | 0.11 MB/h | 0.43 MB/h |

The test's own result for the 60 minutes is -0.53 MB/h, limit 1 MB/h. It is too good: the host was
short of memory, so file pages and up to 0.7 MB of anonymous pages left the PSS during the run.
With the UI's shared window buffer (0.19 MB/h, its size is random) the sum is 0.73 MB/h.

On x86-64 in CI the test passed with 0.67 MB/h over its 60 minutes (nightly run 51232409177, every
job green, on a4fbe4ee: before the audit's fixes to the renewal's failure and hidden-window cases).

The daemon's 0.43 MB/h was traced later: *Memory of the daemon on Linux*. `softbuffer`'s leak is not reported upstream.

## Memory work item (Q-38, Q-47, Q-48, Q-42; stacked PRs #144 → #145 → #146 and this record)

Done: the window presenter behind `ferrum-platform`'s `WindowPresenter` trait (`present`, ADR
0029, Q-49): `softbuffer` on Linux and Windows (moved from `ferrum-app`), and on macOS an opaque
`CALayer` over the window's view showing an `IOSurface` the renderer paints in place, with buffer
ages (damage-limited repaint on macOS too). A surface the compositor still reads is never painted:
up to 3 surfaces, the third only while both others are in use, the ones not shown purgeable; with
all in use the frame waits one display interval (the event loop's deadline, only while a frame
waits, `ferrum-app` `paint/retry.rs`). Since #170 a surface the compositor still reads is never made
purgeable; it is released by a bounded check on the same deadline after a frame. The text path's per-size state is bounded by a `dhat` test
(`ferrum-render` `tests/text_size_memory.rs`, Q-47). The ConPTY resize repaint is reconciled
with the history (`ferrum-vt` `repaint.rs`, `PtyResize::output_after_resize`, Q-48), including a
program that keeps the cursor hidden.

Measured (release builds). Every run is listed with its conditions; the M2 is the maintainer's
Mac (Apple M2, macOS 27.0.1), `phys_footprint`, UI + daemon, 1-minute load from `uptime`:

| Measurement | Runs |
|---|---|
| `AC-MEM-01` on the M2, head of the stack (up to 3 surfaces) | 36.87 (load 7.2), 41.62 (4.7), 36.91 (4.9), 41.39 (4.2), 36.39 MB (3.4), window visible at every sample; three more runs that also sampled idle wakeups: 41.37 (3.0), 36.13 (3.7), 40.49 MB (4.8); the verifier's runs: 41.72, 41.22, 36.67 MB |
| Refused presents and deadlines during each of those fills | 3/1, 3/1, 3/1, 4/1, 2/1, 4/1, 3/2, 2/2 (refused / deadlines fired) |
| Idle after the output stopped, M2 (`ps` CPU time over 10 s; `top -stats idlew`) | 0 CPU time in every run; idle wakeups 0 in four 15 s intervals of one run, 2 in the single 30 s interval of two other runs; `4aff07f`: 0; the verifier: 0 in 30 s in three runs of the head and three of the base |
| `AC-MEM-01` on the M2, the first presenter (2 surfaces, painting a surface still in use) | 39.6, 40.4, 37.9, 37.9, 38.7, 38.7 MB; 33.3 MB with the window covered at the sample and its surface released (not a reference-scenario result) |
| `AC-MEM-01` on the M2, 2 surfaces waiting for a free one through redraw requests | 41.11 MB (load 5.5): 5 frames shown, 1 361 301 refused presents, 10.0 s of CPU in 10 s of idleness (the deadlock behind Q-49's addition); with 3 surfaces that way: 40.93 MB, 11 436 refused presents, 0 CPU at idle |
| `AC-MEM-01` on the M2 at `4aff07f` | 55.6, 55.1, 56.6, 57.0, 60.4, 69.3 MB; 62.3 MB with the window hidden at the sample |
| UI `footprint -v`, filled scenario, M2 | before: IOAccelerator 22–28 MB, CoreAnimation 5.3 MB, the frame `Vec` 5.2 MB; after: IOSurface 5.2 MB counted (a second one counted in some samples: 10.4 MB), IOAccelerator 3.0 MB, CoreAnimation 0.3 MB |
| `AC-MEM-01` on the hosted macOS runner | the WP-08 stack: 48.1, 45.1, 42.9, 46.3, 50.7, 46.8, 52.7, 52.3, 51.5, 49.9, 48.6 MB (Q-38); this stack with the first presenter: 32.2 (#144, run 49623570425), 32.1 (#145, run 49623573326), 31.9 (#146, run 49623584777), 32.3 MB (this record, run 49665601963); #143 alone, still on `softbuffer`: 51.5 MB (run 49622733377) |
| `AC-MEM-01` on the hosted Linux and Windows runners | before: Linux 21.8 MB PSS, Windows 17.5 MB Private Working Set (run 48703255844); this stack: Linux 21.6, 21.4, 21.8, 21.8 MB; Windows 17.5, 17.1, 17.4, 17.3 MB |
| `NFR-PERF-01` on the M2, window visible (`cargo xtask latency --against 4aff07f`, 6 pairs of 300 keys) | head (load 4.5 → 3.3): p50 0.23–0.48 ms, p99 1.22, 1.22, 1.55, 1.58, 3.11, **10.20 ms**; `4aff07f`: p50 0.96–1.66 ms, p99 2.45–10.81 ms; pooled ratios p50 0.282, p99 0.345. The verifier (against `4a231b3`, 12 pairs): head p99 0.86–1.27 ms, base 2.99–15.55 ms. The first presenter: p50 0.48–0.58 ms, p99 1.17–5.37 ms against p50 1.43–2.36 ms, p99 12.7–22.5 ms |
| `NFR-PERF-01` on the hosted macOS runner (informational, Q-42; the 2× ceiling gates) | the first presenter: #144 p99 2.5–16.5 ms, #145 2.4–20.0 ms, #146 1.6–2.6 ms; this record attempt 1: one run 21.7 ms, **over the 2× ceiling** (the base's run in the same job had a 511 ms key), passed on the rerun. Up to 3 surfaces: #144 run 49686854274 **failed the 2× ceiling** (pair 3: p99 43.955 ms, max 218.8 ms; base 6.7–7.9 ms); this record run 49688321401 passed (p99 2.7–13.6 ms, one run with max 107 ms; base 2.5–11.2 ms) |
| Benches on the M2 (`cargo xtask bench --against 4aff07f`, 24 benches) | all within +10 %: `render_repaint/dense_200x60` 0.740 ms (+0.3 %, NFR-PERF-03), `vt_parse/ascii_8mib` −2.4 %, `vt_parse/ascii_8mib_no_history` +3.3 %, the rest within ±1.7 % |
| Heap a new text size costs outside the glyph cache (64 sizes, two weights, `dhat`) | 19 KB (gate 64 KiB) |
| Q-47 on the WP-09 tip with the first presenter (M2, UI) | title at its size 27.48, 27.56 MB; at body size 27.20, 27.82, 27.69 MB |
| `views::a_resize_repaint_does_not_enter_the_history` on the Windows runner, repeated | before: 2 failures in 300 runs (LINE92 lost after 30 → 12 rows; run 49562162874); with the first reconciliation: 0 failures in 600 runs (run 49565345050); with this one (the repaint also ended by a cursor move or a row that is not its copy): 0 failures in 600 runs (run 49686012043) |

Open items / not verified:
- MV-08-10: the composited macOS window by eye (the agents' session cannot capture the screen).
- `cargo xtask idle` (`AC-PERF-06`, `docs/08`) did not exist then; idleness was measured with `ps`
  and `top` as above.
- The UI process base (Q-38: 4.5 MB by WP-17) is unchanged by this item: the M2's `UI-BASE` reads
  14.5 MB (the first frame without its surface and the glyph cache).

Next: WP-10 (Q-40's macOS chords).
## WP-09 Projects and sidebar (stacked PRs on WP-08: project → proto → daemon → config → ui → app → docs)

Done: `ferrum-project` marks the synthetic *Scratch* project (`kind = "scratch"`), builds a
recipe from its parts and tells a usable icon (`is_icon`: one glyph, at most `MAX_ICON_BYTES`).
`ferrum-proto` 1.3 (`PROJECTS_MINOR`): `NewProject` (color, icon, startup recipe), `RemoveProject`,
`OpenProject`, `QuickTerminal`, `DuplicateLayout`, `ProjectChange::SetRoots`,
`ProjectEvent::Removed`, `SessionEvent::Started` (pid, start, profile); the requests that show a
session carry a request id and the daemon answers the asking client with `Answered` (the session
to show, or none) after the events the request caused; a 1.3 daemon leaves the new messages out
for older clients. `ferrum-daemon`: a new project opens with its recipe (names, profiles, roots,
the layout of its arrangement, the startup command typed with Enter), a project without sessions
opens with its recipe or one session, quick terminals share one Scratch project (found by kind
after a rename or a restart), removal closes the sessions and deletes the file, Duplicate layout
copies the split tree with new sessions, project files are named `<id>.toml` and the
`<id>.toml.toml` files of earlier builds are renamed when loaded (the newer valid one wins when
both exist; tested from a data directory in `main`'s layout through update, removal and restart).
`ferrum-config`: `window.tooltip_delay_ms`, `window.drag_threshold`,
`appearance.chrome.dialog_width` (Q-30). `ferrum-ui`: rename in place (double-click, `F2` on the
keyboard's row, the menu; a header's double-click does not collapse it), drag and drop of headers
and sessions with the 2 px drop line and the same moves from the keyboard, the project menu (`…`,
right-click, the Menu key, `Shift+F10`; items a 1.2 daemon cannot do shown disabled with the
reason), the color/icon picker, middle-click close, the session tooltip, the session chips
(branch when it differs from the project's, the running command from the title, the exit code),
the new-project and add-directory dialogs (branches, *not a folder*, *not usable* for paths the
daemon cannot store, picker and path field, swatches and `#rrggbb`, icon, recipe presets and
sessions; *Create* only once every field is valid; the body scrolls with the most directories and
recipe sessions the limits allow), the quick switch (`Ctrl/Cmd+P`, fuzzy with the best alignment
and full lowercase), the empty state; every overlay control and the empty state's buttons are
Tab/Shift+Tab stops with hover, pressed and focus looks; overlays are laid out on events, not
while painting, and a shrinking one repaints what it uncovered. `ferrum-app`: the actions sent to
the daemon (a 1.2 daemon gets the 1.0 forms: one Scratch project reused, the new project's color
and icon after it is created), the window shows the session a request names and nothing else, a
project opens on an explicit show and at startup only when no session was ever started (closing
every session starts none), folders dropped on the sidebar (the pointer is read at the drop,
Q-46), next/previous project, `projects.new_session_root`, the chips' branches read by the IPC
thread, and the folder picker as the helper process of ADR 0025 decision 3: `ferrum
--pick-folder <token>` (`rfd` 0.18.0) prints the chosen folders as the OS holds them and exits;
the IPC thread starts it (one at a time, `MAX_PICKERS`) and its read of the daemon also waits on
the helper's output (`ferrum_platform::child_output`: the pipe on Unix, an overlapped named-pipe
read on Windows), read as it arrives so a long answer never fills the pipe, with no other thread
and no timer; a helper that fails, a pick while the daemon is not connected (nothing would watch
the helper), or the connection ending tells the dialog to use its path field. Paths, the
sessions' cwd included, stay `PathBuf` up to the protocol, which takes only UTF-8 (`docs/11`
§4); the chips' branch entries follow the live sessions, at most `MAX_BRANCH_DIRS`. On macOS Enter on a sidebar item with keyboard
focus renames it (`docs/09` §7, the macOS column of *Rename session*).

PROVISIONAL (no chord in `docs/09` §7; `FR-UI-014` asks for one): `project_menu` `Shift+F10`;
`move_item_up`/`move_item_down` `Alt+Shift+Up/Down` (`Cmd+Opt+Shift+Up/Down` on macOS);
`move_to_previous_project`/`move_to_next_project` `Alt+Shift+Left/Right`
(`Cmd+Opt+Shift+Left/Right`). All rebindable in `keybindings.toml`.

Exit clauses of `docs/12` WP-09 ("AC-PROJ-01, AC-UI-01 (logic part)"):

| Clause | Covered by |
|---|---|
| `AC-PROJ-01` two roots, sessions grouped, layout persisted across restart | `ferrum-daemon` `tests/projects_files.rs` |
| `AC-PROJ-01` branch shown | `ferrum-app` `app/projects/tests/branches.rs`: the IPC thread reads each session's branch, the sidebar model's chip shows it |
| `AC-UI-01` rename | `ferrum-ui` `widgets/sidebar/tests.rs`, `window/keyboard_tests.rs` |
| `AC-UI-01` reorder, move between projects via DnD | `ferrum-ui` `widgets/sidebar/tests.rs` (and by keyboard, `window/keyboard_tests.rs`) |
| `AC-UI-01` split, resize, zoom | WP-10 (see its section above) |

Measured on the maintainer's Mac (Apple M2, release builds) on 2026-12-10, the WP-08 tip
`bc435a4` measured in the same session, runs alternating between the two trees:

| Measurement | WP-09 | WP-08 tip |
|---|---|---|
| Sidebar paint path (`ferrum-ui` `tests/alloc_sidebar.rs`, `dhat`) | 0 allocations over 100 hover frames, 100 drag frames, and 100 whole frames each with the menu, the quick switch, the new-project dialog, the tooltip and a rename | — |
| Steady-state frames (`tests/alloc_frame.rs`, `dhat`) | 0 allocations over 100 frames | 0 |
| Folder picker helper with `NSOpenPanel` open (MV-09-4, 2 runs) | peak RSS 48.0 / 48.1 MiB, `phys_footprint` 15 / 14 MB | — |
| `cargo xtask memcheck` (`AC-MEM-01`, `phys_footprint`, 3 alternating pairs) | UI 50.56 / 50.68 / 50.48 MB, daemon 12.53 / 12.29 / 12.30 MB, combined 63.10 / 62.97 / 62.78 MB | UI 48.48 / 45.61 / 45.04 MB, daemon 12.22 / 12.85 / 12.39 MB, combined 60.70 / 58.46 / 57.43 MB |
| `cargo xtask memcheck --daemon-only` | 10.99 MB | 10.98 MB |
| `cargo xtask memcheck` against the final WP-08 tip `8953b1b` (2 alternating pairs, after the rebase) | UI 50.81 / 49.94 MB, daemon 12.32 / 12.47 MB, combined 63.13 / 62.41 MB | UI 44.43 / 55.02 MB, daemon 12.40 / 12.58 MB, combined 56.84 / 67.60 MB |
| `cargo xtask latency --against bc435a4` (6 alternating pairs, 300 keys each) | p50 1.73–1.81 ms, p99 8.9–19.3 ms | p50 1.72–1.81 ms, p99 8.2–14.9 ms |
| Paired latency ratios WP-09 / WP-08 (pooled; 95 % lower bound) | p50 1.011 (0.994), p99 1.121 (0.964): not regressed (the lower bounds are under 1.10, Q-45) | — |
| Release `ferrum` / `ferrumd` (macOS arm64, `NFR-SIZE-01`) | 3.41 MB / 2.45 MB | 3.20 MB / 2.40 MB |

The memcheck gate fails on this Mac for both trees (Q-38, open since WP-08), and the p99 target
for both (Q-42). The daemon is unchanged: a first measurement of this stack showed +0.56 MB in
`ferrumd`, bisected to `ferrum-platform` linking Core Graphics into every binary; the pointer
query now looks Core Graphics up at runtime and the daemon is back to WP-08's figure. The UI
process ends the reference scenario 2.1 MB higher at the median (WP-08's runs this session and
earlier ones range from 43.96 to 53.71 MB, WP-09's from 50.48 to 54.26 MB with one 39.67 MB
outlier). The scenario starts differently: WP-08 showed a session at startup (a project over the
home directory), WP-09 shows the empty state's card (title-size text) and then the quick
terminal's session; the glyph cache is the same (0.095–0.098 MB) and no WP-09 path allocates per
frame (`dhat` above). Drawing the card's title at body size instead brings the UI to 46.20 / 44.66 MB (2 runs), so
the difference is the first title-size text drawn (Q-47).

Open items / not verified:
- Q-46 (maintainer decision 2026-12-11, delegated to the lead: A + B + D): `winit` 0.30.13
  gives no drop position and no drops on Wayland; macOS and Windows read the pointer at the drop,
  X11 uses the pointer's last place in the window until WP-11 reads it with `XQueryPointer` (A);
  Ferrum moves to `winit` 0.31 when it is stable (B); Wayland receiving no drops is listed in
  `docs/11` §5 until `winit` delivers them (D).
- Quick switch `Ctrl/Cmd+Enter` shows the session; opening it in a split needs WP-10's splits.
- The folder dialog's memory on Linux (xdg-portal) and Windows, and a selection round trip on
  every OS, need a person at a display (MV-09-4, MV-S3-3): the hosted runners have none.
- Q-47: the UI process's +2.1 MB median in the memcheck scenario against the WP-08 tip comes
  from the empty state's title-size text (at body size the UI measures 46.20 / 44.66 MB); the
  cost sits outside the glyph cache, in `ferrum-render`. Maintainer decision 2026-12-11
  (delegated to the lead, option A): the memory work item right after WP-09 finds and bounds the
  per-size text state (target: the M2 scenario at or under 45 MB); WP-09 keeps the title size.
- Q-38 (memcheck on this Mac) and Q-42 (hosted macOS latency) are WP-08's and unchanged.
- The window behaviors a person must see are MV-09-1 to MV-09-6 (`docs/manual-verification.md`).

Next: WP-10 splits and layouts.


## WP-08 `ferrum-ui` core + `ferrum-app` walking skeleton (stacked PRs #120 → #121 → #122 → #123 → #124 → #125 → #126 → #127)

Done: `ferrum-ui` (pure, no window): logical/physical geometry and the window layout engine
(titlebar 36/38 px or none, sidebar 160–420 px or the 48 px rail, terminal area, status bar, the
1 px border and 6 px resize edges of a client-drawn window on Linux/Windows), Ferrum Dark (every
ANSI color ≥ 4.5:1) and the values `docs/09` fixes as cited constants, the chrome sizes and tints
the spec leaves open as `appearance.chrome` settings; the legacy xterm encoding (keypad Enter,
F1–F20) and the kitty keyboard flags 1/2/4/8/16 with the keypad's own codes (the lock
modifiers, Caps Lock 64 and Num Lock 128, are not reported; the rest of the protocol is WP-15); mouse and focus
reports, alternate scroll; the action system with every `docs/09` §7 command (quick switch
`Ctrl/Cmd+P`, window menu `Alt+Space`), lookups that work on other layouts; the one-line text
input; the viewport cache (visible rows; a history window only while scrolled back, addressed by
`HistoryWindow`, protocol 1.2); color resolution; the terminal view (cursor blinking only while
focused); the titlebar, sidebar (drag-resizable) and status bar with hover and pressed looks; the
window that routes events and paints damage-limited. `ferrum-daemon`: `HistoryWindow` to 1.2
clients, the cursor settings while a program sets none. `ferrum-app`: one window (custom titlebar;
macOS transparent titlebar; `--native-titlebar`) restored from `window.toml`, the main thread plus
one IPC thread (`docs/02` §5; connect, backoff, reads, branch, fonts and the memory meter without
timers), the refusal of a daemon of another version with its restart, the surface released while
hidden, session names per `docs/09` §2, the test script (`FERRUM_TEST_SCRIPT`). `cargo xtask
memcheck` (3 OS, gated), `cargo xtask latency [--against]`, `cargo xtask soak` driving the UI.

Measured (release builds):

| Measurement | Result |
|---|---|
| WP-08 exit: a real shell, `vim`, `htop` in the window | Run on the maintainer's Mac (Apple M2) through the real app, driven by its test script (`docs/evidence/wp08/exit-script.txt`; `htop` 3.5.3 installed with Homebrew for it): `docs/evidence/wp08/shell.png`, `vim.png`, `htop.png` are the window buffer as painted |
| `NFR-PERF-01` keystroke to frame-ready through the real app with the fake PTY echo in `ferrumd` (`cargo xtask latency`, 300 keys; target p50 4 ms, p99 10 ms) | hosted (run 48686313808, 6 runs each): Linux p50 0.28–0.38 / p99 0.63–0.90 ms, Windows 0.23–0.27 / 0.32–0.37 ms, macOS 0.90–1.10 / **8.9–18.8 ms, over 10 ms in 4 of 6**; the head's macOS run 48689995185: attempt 1 p99 11.2 and **24.4 ms, over the 2× ceiling (failed)**, attempt 2 p99 7.3–12.8 ms (passed) (Q-42); the relative gate claims a slowdown only with 95 % confidence (Q-45) |
| `AC-MEM-01` reference scenario with the UI (`cargo xtask memcheck`, gated on 3 OS) | hosted, head (run 48703255844): Linux 21.8 MB PSS, Windows 17.5 MB Private Working Set, macOS 48.6 MB `phys_footprint`; every macOS runner run of this stack: 48.1, 45.1, 42.9, 46.3, 50.7, 46.8, 52.7, 52.3, 51.5, 49.9, 48.6 MB, **over the gate in 4 of 11**; maintainer's Mac 57.7–61.6 MB, **over the gate** (Q-38) |
| UI process base with the `docs/03` accounting (`UI-BASE`: after the first frame, without the surface and the glyph cache) | hosted, head: Linux 7.5 MB, macOS 12.4 MB, **Windows 2.3 MB**; maintainer's Mac 15.1 MB: over 4.5 MB on Linux and macOS (Q-38). Minimized (surface released): macOS runner 36.1 MB, Windows 6.7 MB (restored 34.8 / 6.7 MB); no window manager acts on Xvfb. During the verification fixes the macOS base read 21.1/27.3 MB because the test script delayed the first frame (Q-38) |
| Soak (3-minute local run, the UI driven) | passes; the 60-minute run is the nightly job |
| Steady-state frames (`ferrum-ui` `tests/alloc_frame.rs`, `dhat`) | 0 allocations over 100 frames of damage applied and painted |
| `NFR-SIZE-01` release `ferrum` (macOS arm64) | 3.2 MB (limit 6 MB) |

Decided (maintainer decisions 2026-12-11, delegated to the lead, `docs/14` §2): Q-38 (`AC-MEM-01`
stays a hard requirement; the 4.5 MB process base stays the target without blocking merges;
WP-08 merges on its exit criterion), Q-40 (on macOS *Next / previous project* moves to
`Ctrl+Cmd+Down / Up`, applied in WP-10), Q-41 (*Toggle sidebar* `Ctrl+Shift+B`/`Cmd+B` as built),
Q-42 (the macOS p99 target is judged on the maintainer's Mac; the runner's number is
informational), Q-43 (ANSI 0 `#1f2227` as built; minimum-contrast enforcement in WP-13), Q-44
(*Focus chrome* `Ctrl+Shift+F6`/`Cmd+F6` as built), Q-45 (the confidence-based latency
comparison as built), Q-48 (the ConPTY resize repaint is reconciled on the repaint).

Open items / not verified:
- The scenario is over 50 MB on the maintainer's Mac and on the macOS runner (4 of 11 runs), and
  the process base over 4.5 MB on Linux and macOS (Q-38); the hosted macOS runner's latency p99
  is over 10 ms in most runs (Q-42).
- The latency harness could not run on the maintainer's Mac with this stack (macOS reported the
  window covered during the run, so no frame was painted); the runners measure it.
- The custom titlebar's window-manager behavior, IME, keyboard layouts and HiDPI need a person
  at a display (MV-08-4 to MV-08-8); Linux and Windows run the same exit script in CI only
  through memcheck, latency and the soak.
- Not in this WP (later WPs per `docs/12`): selection and clipboard (WP-11), splits (WP-10),
  project CRUD (WP-09), palette and settings UI (WP-13), the rest of the kitty protocol (WP-15).

Next: WP-09 projects and sidebar; then the memory and hardening work item (Q-38): cut the macOS
UI growth after the first frame (IOAccelerator/CoreAnimation, 15 → 37 MB on the runner) and the
per-size text state (Q-47) to bring the M2 reference scenario to 45 MB or less, re-measure the
latency on the M2 with the window visible (Q-42), and fix the ConPTY resize repaint (Q-48);
WP-10 applies Q-40's macOS chords; WP-13 adds minimum-contrast enforcement (Q-43); the process
base meets 4.5 MB by WP-17 or WP-17 presents a measured per-OS floor (Q-38).

## WP-07 `ferrum-render` (stacked PRs #99 → #108 → #100 → #101 → #102 → #103 → #109 → #104 → #105)

Rebuilt after the single-pass audit of 2026-11-26 (37 items, Q-35, Q-36). Done: the embedded
JetBrains Mono 2.304 subset and system families through `fontdb` (no fontconfig; the coverage of
system faces read only when a fallback is first needed), `CellMetrics` with 13 pt = 13 logical px
(Q-36) times the scale factor (#99); the LCD text setting, off by default (#108); the fallback
chain with at most 64 least-recently-used fallback faces, Unicode `Emoji_Presentation` with
VS15/VS16, the glyph cache (key face, glyph, size, subpixel position, weight, synthesis,
antialiasing; a real memory cap with `dhat` proof; oversize glyphs drawn uncached), grayscale
and LCD antialiasing, color emoji, SSE2/AVX2/NEON kernels equal to the scalar one bit for bit,
one `Glyphs` per process (#100); box drawing, blocks and powerline on the cell grid, wide cells
spanning both columns (#101); the `Painter` with row hashes (selection colors included), the
glyph generation in the layout, saturating geometry, cursors spanning wide cells, shaped
clusters (#102); the repaint benches (#103); padded glyph rows, rectangle blends, the ASCII
table and the three-word cell hash (#109); chrome tiles with clipped shadows (#104). The
critical C1 bug (garbled glyphs in the goldens) was swash reusing the rasterizer's buffer
without clearing it; fixed, with a test, and every golden regenerated and checked by eye.
Constants and settings are in the Q-30 row.

| Criterion | Result |
|---|---|
| NFR-PERF-03 (dense 200×60 ≤ 2.5 ms, Q-19, Q-35) | Windows EPYC 9V74 0.91 ms, Linux EPYC 7763 1.11 ms, macOS M1 virtual 1.02 ms (hosted, run 45852750336, medians of three runs); the maintainer's Mac (Apple M2) 0.89 ms. Before the perf commit: 3.20 / 3.69 / 4.03 / 2.82 ms |
| Other benches (same run, after) | typical 0.43 / 0.55 / 0.61 ms, M2 0.42 ms; dense at scale 2 2.25 / 3.02 / 3.52 ms, M2 2.39 ms; four changed rows 68 / 85 / 83 µs, M2 66 µs |
| Zero steady-state allocations | `tests/alloc_paint.rs` (`dhat`, `harness = false`): 0 blocks over 100 frames after 8 warm-up frames |
| Glyph cache cap | `tests/glyph_cache_memory.rs` (`dhat`): heap growth within the cap |
| Golden images | 11 `insta` binary snapshots in `fixtures/render/`, identical bit for bit on the three OS (run 45852750336), so compared exactly |
| Miri (local, Apple M2; the nightly job does not reach this crate yet) | `cargo +nightly miri test -p ferrum-render --lib`: 95 passed, 14 skipped (fixture-font tests: fontdb maps files; tiles built by `tiny-skia`: it compares function pointers, which Miri gives distinct addresses, ruled a tool limitation), 313 s. Golden scenes not under Miri: 56–1 518 s each, about 3 700 s together, over the nightly job's 60 minutes |

Open items / not verified:
- HiDPI on real displays, color emoji with the system fonts and system families by eye: MV-07-2
  to MV-07-4 (the window arrives with WP-08).
- The nightly Miri job on `main` is cancelled at 60 minutes before reaching `ferrum-render`
  (`ferrum-scrollback` 1 645 s and `ferrum-vt` 3 719 s on the hosted runner).

Next: WP-08 `ferrum-ui` + `ferrum-app` (one `Glyphs` for the process, rows converted into `Cell`s,
`SystemFonts::scan` off the UI thread, the LCD setting mapped to `Glyphs::set_antialias` on opaque
backgrounds, `Painter::paint`'s damage presented with `present_with_damage`).

## WP-06 `ferrum-daemon` (stacked PRs #90 → #91 → #92 → #93 → #94 → #95 → #96)

Done: protocol 1.1 (`SearchResults`, `SessionEvent::Failed`/`SessionStatus::Failed` with the
error, `SessionEvent::SpillDisabled`, `FileSetAside`, #90); `ferrum_pty::ExitWatch` (Linux pidfds
in one epoll set, macOS one kqueue, Windows named `pty-exit` threads with `WaitForMultipleObjects`,
one per 63 children (Q-33); no thread per child,
no timer) and non-blocking `PtyWriter::try_write` with its readiness (#91); `ferrum-platform`
`Dirs` (owner-only on every OS), `InstanceLock`, nonce file, IPC endpoint behind traits (Unix
socket 0600; Windows pipe named after the user's SID, owner/SYSTEM DACL, first instance, remote
clients rejected; the peer's user checked after its first bytes, by peer credentials or by
impersonation; the test/tool client verifies the server), `default_shell` (`$SHELL`, the user
database, `/etc/shells`, `/bin/sh`) and `MemoryRelease` (#92); setting
`performance.daemon_exit_grace_secs` (FR-SESS-003, #93); `ferrum-vt` reflow that stops at a
chunk boundary and `ferrum-scrollback` history snapshots for a reader thread (#94); the daemon
(#94): one mio I/O thread and one worker, 64 KiB reads into one shared buffer with a fairness
quantum of 64 KiB and at most 8 reads per session per turn, input written on the loop without
blocking (descriptor writability on Unix, a notification on Windows), the `daemon-worker` (seal,
reflow of a lent terminal that yields every 16 ms (doubling) so output is read, and stops for a newer size, search over a history snapshot while the session runs,
closing, atomic project writes, a bounded backlog where writes of one file coalesce), per-client
views with row hashes and `scroll_delta`, damage paced per session at `max_fps` (at most one frame per interval, input included), congested clients get the latest state, client buffers within the 2 MB reserve,
synchronized output held until the update ends or 150 ms, handshake deadline and mutation rate
limit, attach/detach/snapshot/history rows/scroll/resize, search with soft-wrapped rows joined in
bounded windows (literal, or `regex` with Unicode case folding), the internal `EventBus` and the
daemon `SessionKind` (`docs/02` §9), projects and layouts authoritative and echoed only after their
file is written, files set aside reported to the UI, respawn in the last OSC 7 directory after a
restart (FR-SESS-008), panic isolation around every use of a session's terminal, freed memory
returned to the OS when idle, idle exit, `ferrumd.log` 1 MB x 3 without paths or content;
scenarios against a real `ferrumd`, the frame `dhat` gate and the search bench (#95);
`cargo xtask memcheck --daemon-only`, `cargo xtask flood --against <rev>` and the CI jobs
`memcheck` and `daemon-flood` (#96).

Measured: see the PR bodies of #94-#96 (CI runs of the current tips) for `memcheck --daemon-only`
on the three OS, the NFR-PERF-04 echo p99 with one session flooding (the ordinary test run, debug
daemon; the `daemon-flood` job, release daemon compared with the base commit) and the flood
throughput (the `daemon-flood` comparison is on the p50, Q-34). Local, Apple M2 (loaded machine): release `ferrumd` 2.36 MB stripped (NFR-SIZE-01:
3 MB); daemon search over 10 000 lines 3.2 ms literal, 6.7 ms regular expression (`docs/03` §4:
15 ms).

Constants (internal, anti-hostile or structural): every one is listed with its reason in the Q-30 row of `docs/14` §2 (fairness, frame and history steps, reflow budget, client and input buffers, handshake and mutation limits, worker queues, held events, search windows and regex limits, memory release, test and gate parameters).

Decided: child exits on Windows are watched by named `pty-exit` threads (Q-33); the daemon flood gate compares the echo p50 with base (±10 %), the p99 keeps its absolute 10 ms (Q-34). The daemon's IPC transport is `mio`'s own `UnixListener`/`NamedPipe` on the single loop,
`interprocess` stays for the UI's IPC thread (Q-32). `Select` belongs to WP-11 (selection and
clipboard): the daemon accepts it and does nothing until then.

Not verified here: refusal of another user's peer (MV-06-1).

Next: WP-07 `ferrum-render`, WP-08 (full memcheck with the UI, required `memcheck (linux)`).

## Fix: flaky `dhat` gates (branch `fix/proto-alloc-row-flaky`)

`alloc_row` failed once on ubuntu CI and passed on rerun. Cause: the libtest harness runs the
test on a spawned thread while its main thread still allocates (bookkeeping for the spawned test,
then the channel it waits on); `dhat` counts every thread, so a measured window that opens early
saw 3 to 5 foreign blocks. A counting-allocator probe showed 0 blocks on the test thread in every
failing run. The encoder never allocated. Fix: the six `dhat` test binaries (`ferrum-proto`
`alloc_row`, `ferrum-scrollback` `alloc_push_line` and `memory_budget`, `ferrum-vt`
`alloc_extras`, `alloc_parse` and `alloc_reflow`) are `harness = false` and run on the main
thread through `ferrum_testkit::single_test`; `xtask/tests/dhat_harness.rs` fails if a `dhat`
test uses the libtest harness. `alloc_row` under 48 parallel processes on an Apple M2: 4 failures
in 5 000 runs before, 0 in 5 000 after.

## WP-05 `ferrum-pty` (stacked PRs #62 → #63 → #64)

Done: the `PtyBackend` traits of ADR 0026 (`PtySession` = reader, writer, resize, child, plus a
cloneable `PtyKiller`; `ExitStatus` = `Exited(code)` or `Killed`, FR-SESS-006; readers report a
pollable descriptor or `Readiness::Notify` with `try_read`/`set_notify`), `SpawnSpec::validate`,
`session_env` (FR-SESS-007); the Unix backend (`portable-pty` 0.9.0 opens the terminal; `rustix`
1.1.6, `std::process::Command` and, on macOS, `libc` 0.2.191 for the process table); the ConPTY
backend on `windows-sys` 0.61.2 with **one I/O thread for all sessions** (`pty-io`, overlapped
named pipes through `mio` 1.2.5; maintainer decision Q-31, recorded in `docs/14` §2, `docs/02` §5,
`docs/11` §4 and ADR 0026); shell integration for bash, zsh, fish and PowerShell (FR-SESS-005,
`assets/shell-integration/`); in `ferrum-testkit` the contract suite PT-01..PT-25 plus the
`docs/11` §4 startup case, the helper child `ferrum-pty-helper` and the deterministic
`FakeBackend`; the `pty-stress` CI job (macOS, the native suite 20 times).

Same behavior on all three OS: one program lookup rule, the output ends at `close` (never at the
child's exit), `kill` is immediate, `close` ends every process attached to the terminal, killed
children report `Killed`, writes after `close` fail with `Closed`, no bytes on writer drop, no
thread per session. ConPTY's startup query `ESC[6n` reaches the caller, whose session layer
answers it (W1; the suite's harness does in tests).

Measured (CI runs 45471569752, 45471582839, 45471519388, 45471521852; the cases print their numbers):

| | Linux | macOS | Windows (Server 2025, 26100) |
|---|---|---|---|
| PT-23, 10 sessions, per session (gate 0.11 MB, `docs/03` §2) | 25.8-37.3 KB (RSS) | 67-80 KB (RSS) | 19.7-51.2 KB (private bytes) |
| PT-18, 64 MB flood (recorded, not gated) | 3.06 s, 22.2 MB/s | 1.60 s, 42.5 MB/s | 10.3 s, 6.6 MB/s |
| Startup bytes before the child's output (`docs/11` §4) | none | none | `ESC[6n`, then after the answer `ESC[?9001h ESC[?1004h ESC[m ESC]0;<title> BEL ESC[?25h`; no clear screen |
| PT-09 under load (`pty-stress`) | n/a | 20/20 | n/a |

Not verified (manual, `docs/manual-verification.md`): Windows < 26100 and ARM64 (MV-05-1/2; PT-12
matters on older conhost); fish, pwsh 7, Windows PowerShell on desktop Windows and login shells
(MV-05-3; CI runs PowerShell 5.1 under `PSExecutionPolicyPreference=Restricted`).

Next: WP-06 `ferrum-daemon` (mio loop with `Readiness::Fd` and `Readiness::Notify` through a
`mio::Waker`, the W1 answer in the session layer, a writer thread per session, `session_env` and
`shell_integration::inject` at spawn).

## WP-03 `ferrum-proto` (stacked PRs #65 -> #66 -> #67)

Done: row encoding for damage (`encode_row`, `decode_row`; styles carry resolved colors and an
index into the block's `LinkTable`, which stores each URI once, never a session-local id, ADR
0028), `RowBlock` capped at `MAX_ROW_BLOCK_BYTES` so every `Snapshot`/`Rows`/`Damage` message
fits one frame (`Snapshot` carries the screen rows that fit, `Rows` the rest and the history), framing (`u32` little-endian length + `postcard`, the whole frame at most 4 MiB, checked
from the header), the message set of `docs/02` §4 (`SessionKind`, one reserved variant per
Phase 2 area; after `Welcome` the full state as `ProjectEvent::Created`/`SessionEvent::Created`
items, then `Synced`; `Killed` apart from `Exited`), versioning and the handshake
(`ProtocolVersion` 1.0, same major required, lower minor used; constant-time nonce equality; the
handshake bytes pinned for every major), length-capped lists without nesting, validated ranges
(`Percent`, `PerMille`), `ProjectId` as a UUID (maintainer decision Q-29), redacted `Debug` for
user content (`Text`, `Bytes`, rows, nonce), golden vectors for every variant at every nesting
level, the `decode` fuzz target in the nightly matrix, README. Dependencies: `postcard` 1.2.0
(bumped from the 1.1.3 of `docs/07`), `uuid` 1.29.3 (the workspace entry of WP-04,
no features in `ferrum-proto`; the same `Uuid` as `ferrum-project`'s `ProjectId`), `serde` 1.0.229 (re-verified), all latest stable on 2026-11-24.

| Criterion | Result |
|---|---|
| Golden vectors | `tests/golden.rs`: 24 client and 26 daemon frames plus 29 nested values (every enum variant, a row per underline style) encode to the committed bytes and decode back |
| Version negotiation | `tests/handshake.rs` (8 tests, including the pinned handshake bytes for another major) plus the `negotiate` doctest |
| Round trip | `tests/row_roundtrip.rs` (rows), `tests/message_roundtrip.rs` (every variant of both message enums) |
| Frame cap | `tests/frame_budget.rs`: a 1 024 x 512 screen with the `ferrum-vt` worst case per cell goes out in several `Damage` frames, and a full `Snapshot` with a 1 024-byte title fits one, each at most 4 MiB; `frame.rs` tests the cap at exactly 4 MiB with the header |
| dhat | `tests/alloc_row.rs`: 0 blocks over 100 passes of a 200-column row, a 60-row `RowBlock` and its `Damage` frame after warm-up (fails as intended when a buffer is re-created) |
| Fuzz | `decode`, 60 s local run on an Apple M2 on the final code: 11 326 808 runs, no crash; corpus = the golden frames |
| Benches (Apple M2, informational) | `proto_encode/row_200_cols` 1.38 us, `proto_encode/damage_200x60` 91.2 us; `docs/03` names no target, so no ceiling and no baseline yet (`benches/baselines/README.md`); nightly gates them against the previous commit |

Constants chosen (internal protocol and safety caps, Q-30): `PROTOCOL_VERSION` 1.0, `NONCE_LEN`
32 bytes, `MAX_LIST_ITEMS` 1 024, `ROW_BLOCK_HEADROOM` 4 KiB (reasons in the crate README).
`MAX_FRAME_LEN` 4 MiB is the spec's (header included, auditor's literal reading). No new open
question.

Open items: the reply messages of search and copy are not in `docs/02` §4 and arrive with WP-11
and WP-12 as additive variants; `Layout` tree-shape validation belongs to the daemon (WP-06/WP-10).
Next: WP-06 `ferrum-daemon` after WP-05.

## WP-04 `ferrum-config` and `ferrum-project` (stack #57 → #58 → #59 → #60)

Four stacked PRs (merge in order): #57 `feat/config-settings-store` (settings model, keybindings
and theme models, versioned TOML store, migration framework, synthetic v0 → v1 fixtures, `load`
fuzz target, `ferrum_testkit::temp::TempDir`), #58 `feat/config-archive` (`.ferrum` export/import,
tar + zstd, owner-only staging through `ferrum-platform`), #59 `feat/project-model` (project
model, layouts, startup recipes, project limit settings, UUID ids), #60 `feat/project-git-head`
(`.git/HEAD` reader, this entry). The first audit found 32 blockers; all are fixed in the stack
(maintainer decisions Q-29 and Q-30 recorded in `docs/14` §2).

- **Settings** (`FR-UI-007`, `FR-DATA-001`): one table per `docs/09` §8 section, including the
  ones the spec lists that were missing at first (per-font ligatures, editor command template,
  bell urgency hint, pasted images and their directory, multi-window behavior, default root of new
  sessions, recent projects, spill disk cap, import/export caps, project limits, and title reporting
  fixed at off as `docs/09` §8 lists it). Unknown keys are
  ignored; numbers are range-checked. `keybindings.toml` and `themes/*.toml` have typed models
  and their own schemas.
- **Store and migrations** (`FR-DATA-004`): `schema_version` in every file (missing = 0); pure
  migration steps over the TOML table; reads capped at 1 MiB; corrupt files moved to
  `<name>.bad-<unix secs>` by hard link (a copy only where links are unsupported; never replacing
  a backup, non-UTF-8 names kept) and defaults loaded;
  only the error kind is logged; files from a newer version refused and left untouched; atomic
  saves (temporary sibling, `fsync`, rename). Version 0 of `settings.toml` is synthetic
  (`fixtures/config/README.md`); migrating it gives exactly the v1 fixture.
- **Archive** (`FR-DATA-002`/`003`): manifest first, then `config/`, `data/`, optional
  `scrollback/` (entries 0600). Export never follows symbolic links, writes ustar headers with
  fixed metadata, refuses names that collide up to case or NFC (files and every directory on the way) and paths a ustar header cannot
  hold. Import reads entries raw (GNU long-name and PAX entries refused before their payload is
  read), accepts only regular files with portable names in a known section, enforces entry, file,
  total and stream caps from the settings and a 4 MiB zstd window, and extracts into a fresh
  staging directory created through `StagingFs` (owner-only 0700/0600 functions in
  `ferrum-platform`), removed on any error. Merge/replace and root remapping: WP-14.
- **Projects** (`FR-PROJ-001`/`002`/`003`/`005`/`007`): `Project` is valid by construction
  (`TryFrom<ProjectParts>`, also on deserialization): UUID id (Q-29), non-blank names without
  control characters, single-grapheme icon, at least one distinct absolute root, sessions with
  stable keys, valid profiles and absolute last cwd, a layout whose panes are distinct known
  sessions (balanced `Layout::equal`, depth ≤ 32), a recipe with relative sub-directories and
  one-line commands (presets *One terminal* and *Front + back*, names derived from the roots).
  Files are held to hard caps; the user's limits from `[projects.limits]` apply on edit.
  Persisted by the daemon (WP-06) as `<data_dir>/ferrum/projects/<uuid>.toml`.
- **Git** (`FR-PROJ-004`): `read_head` walks up to the nearest `.git` (directory or `gitdir:`
  file), handles branches, unborn branches, detached SHA-1/SHA-256, other refs, linked worktrees
  and submodules; opens regular files only, 4 KiB cap; no polling.

Exit criteria evidence: `synthetic_v0_migrates_to_the_v1_fixture`,
`v0_file_loads_as_migrated_settings_and_saves_as_v1`, `migrating_a_migrated_table_changes_nothing`
(property); `export_then_import_reproduces_every_file` plus the hostile-archive tests in
`crates/ferrum-config/tests/archive.rs` (long-name and PAX bombs, zstd window, traversal, links,
caps, collisions); `crates/ferrum-project/tests/git_head.rs` (fixture repositories built in
temporary directories: branch, nested start, detached, linked worktree with absolute and relative
`gitdir`, submodule, broken repositories, FIFO `HEAD`). No sleeps, no real user directories, no git
binary.

**Values the spec does not fix (maintainer decision Q-30).** Every such value is a user setting
with its reason on its type, listed in `docs/14` Q-30: appearance (font size 13 pt 6–72, line
height 1.0 0.8–2.0, letter spacing 0 −2–10, padding bounds 0–64, bold-is-bright off, block cursor,
blink on, no ligature fonts, comfortable density, animations on, reduced motion off), terminal
(scroll speed 3 1–20, word characters `-_.~/:@`, copy-on-select off, smart copy off, editor
`{editor} {file}`, urgency hint off, Option-as-Alt none, kitty keyboard on, images on, pasted
images on), window (sidebar expanded, all status items, current window, ask on close), projects
(first root, 10 recent 0–50, restore layout on, limits 16 roots 1–64, 128-character names
16–1 024, 256 sessions 1–1 024, 32 recipe sessions 1–256), performance (spill threshold
1 024–1 000 000, spill disk cap 256 MiB 16–4 096, caches 1–64 MiB), updates (check on, stable),
import/export (10 000 entries 100–100 000, 5 184 MiB 64–65 536). Anti-hostile constants with
documented reasons: 1 MiB TOML read, 16 backup names, 4 KiB manifest, 4 MiB zstd window, archive
path depth 8 / component 255 bytes / 256 characters in errors, layout depth 32, per-mille ratios,
icon 64 bytes (longest emoji sequences are 35), 4 KiB `HEAD`/`.git` files, 1 KiB ref names, 64-character key and action names,
4 KiB commands and paths.

Dependencies (verified latest stable on crates.io 2026-11-24, `default-features = false`, docs/07
rows): `toml` 1.2.2, `tar` 0.4.46, `zstd` 0.14.4, new `unicode-normalization` 0.1.26 (config), new
in v1.0 `uuid` 1.29.3 (project, Q-29); `unicode-segmentation` now also used by project.

Gates (macOS arm64, Rust 1.100.0, stack rebased on `main` after the WP-02 merge): `cargo xtask
check` green; every commit of the stack passes clippy `-D warnings` and the WP-04 crates' tests
(`git rebase -x`); MSRV 1.97.0 (`cargo +1.97.0 test --locked -p ferrum-config -p ferrum-project
-p ferrum-platform -p ferrum-testkit`) green; Miri with the nightly job's flags green for
`ferrum-config` and `ferrum-project` (archive tests and the FIFO test cannot run under Miri: zstd is
C code and `mkfifo` is a process; the 70 000-pane layout case runs outside Miri only); fuzz `load`
60 s: 2 359 649 runs, no crash. Size impact of tar + zstd (cargo bloat, probe binary, stripped,
LTO): +728 KB, of which `zstd_sys` 216.7 KiB; it lands in the UI binary with WP-14.

Not in WP-04 (spec puts them later): cwd tracking logic (WP-12), import merge/replace and path
remapping dialogs (WP-14), built-in themes and importers (WP-13). Next: WP-05 `ferrum-pty`.

## WP-02 `ferrum-vt` (stack of PRs rebuilt on `main` after the audits of 2026-11-23)

Done: `ferrum-scrollback::{pop_front, skip_front, clear}`, a line over the size limits kept clipped
and counted, pending chunks sealed on the worker (`take_pending`, `ChunkSealer::seal`, `install`;
Q-21 amendment, `MAX_PENDING_CHUNKS` = 2 per Q-26 as amended, ADR 0028 decision 8); the crate (cell/color/
row/extras/graphemes, ring grid, modes, charsets, tabs, SGR with underline styles and colors,
ED/EL/ECH/ICH/DCH/IL/DL/SU/SD/REP, scroll regions, alternate screen, OSC 0/1/2/4/7/8/10/11/12/52/
104/110-112/133/9;4, DA/DSR/CPR/XTVERSION, DECRQM, DECRQSS safe subset, kitty keyboard stack per
screen, mouse/focus/paste/sync mode state, hyperlinks with released ids (history summarized at
push time, amortized sweeps), shell marks, damage tracking, event sink, selection model, resize
with streaming reflow); the sequence watchdog (cap at the exact byte, discard to the
terminator); `xtask import-alacritty-refs`; `docs/user/compat.md`; ADR 0028 (accepted, Q-21 to
Q-28 recorded in `docs/14`); README.

Audit rounds 1 (44 items) and 2 (38 items) are addressed in this rebuild; the maintainer
decisions Q-21 to Q-28 are in `docs/14` §2 and ADR 0028. Q-25: protected erase removed, all 45
Alacritty reference tests imported and passing. Q-26: one pending chunk missed the ASCII target on
the M2 (353 MB/s, 48 % inline seals) and was reported back; the amended decision is two
(0.18 MB, the sealed allowance lowered to 0.36 MB), which meets it there (below). Q-27: the
reference-machine run is the maintainer's (MV-WP02-1), pending. Q-28 (2026-11-24): absolute MB/s
gates on GitHub-hosted runners are meaningless (a different CPU each run); ASCII with the push is
optimized as far as reasonable and accepted as measured. Best with the push on: 292 MiB/s (EPYC 9V74,
Windows), 369 MiB/s (Xeon 6975P-C, Linux), 406 MiB/s / 426 MB/s (Apple M2); without history
541-607 MiB/s on x86. Kept from the x86 A/B (3 rounds, +4-7 %): ring index without a division,
last-style cache, ASCII scalar-count shortcut.

Evidence, Apple M2 (not the reference machine; shared with other builds, load average 5 to 11;
criterion medians, fixture inputs; the table is in ADR 0028):

| Criterion | Result |
|---|---|
| Q-21 NFR-PERF-02 with the scrollback push on, `MAX_PENDING_CHUNKS` = 2 | `vt_parse/ascii_8mib` 418.5 MiB/s (439 MB/s, target 400) with 5 286 of 64 550 chunks (8.2 %) sealed inline, `vt_parse/sgr_heavy_8mib` 211.5 MiB/s (222 MB/s, target 120): **met on the M2** (with one pending chunk ASCII was 336.5 MiB/s, 48 % inline: missed, Q-26 amended). Memory: `memory_report` sealed 0.338-0.343 MB, pending 0.086 MB, within the 0.36 / 0.18 MB allowances. x86 hosted runners and i5-9400: accepted as measured (Q-27 amended, Q-28) |
| Q-22 reflow of 10 000 lines (`vt_reflow/10k_lines_200_to_100_columns`) | 36.8 ms after the streaming rewrite, **3.44 ms** at the round-3 tip on the M2 (target 40 ms); x86 hosted runners 3.4 ms (Q-27 amended) |
| Worker seal | `scrollback_seal/fixture_chunks` 1.81 ms (451.7 MiB/s), ceiling 4.29 ms |
| Ceilings | `xtask/src/bench/baseline.rs` covers the with-push parse benches (2x target), the worker seal and the reflow; the vt and `scrollback_seal` baselines are **not** in `windows.json` (the maintainer saves them on the i5-9400, MV-WP02-1) |
| Alacritty ref-tests | 45 of 45 imported and passing (Q-25: `selective_erasure` included, protected erase not implemented) |
| vt fixtures | `tests/fixtures.rs` checks every sequence of `fixtures/vt/implemented.txt` has a positive and a real malformed-input case; boundary cases are named `edge_` |
| Unicode vectors | official `GraphemeBreakTest.txt`, `emoji-sequences.txt`, `emoji-zwj-sequences.txt` (Unicode 17.0.0, `fixtures/unicode/`) plus `tests/unicode_vectors.rs` |
| Property tests | `tests/reflow.rs`, `tests/chunking.rs`, `tests/fuzz_seeds.rs`, `ferrum-scrollback/tests/{pending,roundtrip}.rs`: failing seeds are saved under `proptest-regressions/` |
| dhat | `tests/alloc_parse.rs` (64 KiB reads like the daemon): 0 blocks per pass in steady state without history, with the push on, and with a worker that holds the handles while a 64-line history evicts them; sealing allocates exactly the blob; `tests/alloc_extras.rs`: a full extras table under new colors and refused links allocates nothing; the first use of a new cluster or link allocates once, bounded by the table caps |
| Fuzz | `crates/ferrum-vt/fuzz` target `parse`; the 30-minute CI run on 9451268 (the round-2 tip, run 45201563547) was clean, evidence for that commit only; the local run on the round-3 tip is in the PR |

Open items / not verified:
- The i5-9400 run and its baselines (Q-27, MV-WP02-1). The daemon wiring of the worker seal is
  WP-06 (ADR 0028 consequences).
- Linux and Windows runs of the benches; `vttest` (manual list is WP-17/WP-20); Miri and ASan on
  the new code run in the nightly workflow only.
- Behavior notes: a shell mark on a continuation row stays with the row open when it is fed
  (streaming reflow); RIS also empties the hyperlink table.
- Next: WP-03 `ferrum-proto`.

## WP-01 `ferrum-scrollback` (stack of PRs from `docs/adr-spill-without-mmap`)

Done: ADR 0027 (spill without mmap), the crate (encoding, style table, chunks, spill ring, search,
memory report, `decode_chunk`), property/spill/search/dhat tests, the `SpillStore` contract suite in
`ferrum-testkit`, the product fixture generator in `fixtures/output/`, criterion benches with
baselines, a real `cargo xtask bench`, the `decode_chunk` fuzz target with committed corpus, and
`.github/workflows/nightly.yml` (ADR 0022). Next: WP-02 `ferrum-vt` (grid, reflow on top of this
store; the live-grid line of `docs/03` §2 is re-measured there).

Per-session memory re-measured with the product fixture generator (Q-17; 12 000 logical lines fed,
10 000 rows retained, `dhat` requested bytes reconcile with `memory_report()` to 84 bytes, seeds 1-3):

| Content | Hot chunk | Sealed | Crate misc | Shared LZ4 scratch | Crate sum |
|---|---|---|---|---|---|
| Reference mix (`Mixed`) | 85 735-85 848 B | 338 264-342 854 B | 876 B | 106 594-106 698 B | 424 875-429 578 B |
| Random ASCII (`Entropy`) | 85 687-85 784 B | 706 238-708 977 B | 876 B | 106 594-106 698 B | 792 801-795 626 B |

- Reference mix: with the live grid 0.176 MB and read buffer 0.066 MB of ADR 0024 (the grid is
  WP-02, the buffer WP-06; not re-measurable here) a session is 0.667-0.672 MB, inside the 1.0 MB
  allowance; hot chunk within 0.10 MB (asserted by `tests/memory_budget.rs`). **No Q-21**: the
  reference scenario is within budget. Random ASCII is the already-recorded Q-17 over-allowance
  case (about 1.04 MB per session); the WP-08 gate decides.
- Generator achieved mix (counted by `tests/fixture_mix.rs`): colored 33-37 %, mean columns 66-74,
  non-ASCII 3.9-6.1 %, long lines 1.2-2.8 %, 4.0 runs per colored line, 12 160-12 260 rows.
- `push_line` allocation (dhat, `tests/alloc_push_line.rs`): 0 blocks inside a chunk; exactly 1
  block (the sealed blob) on the push that seals; the LZ4 hash table is reused (`CompressTable`).

Benches (`cargo xtask bench`, medians). The committed baseline `benches/baselines/windows.json` is
from an i5-9400 / Windows 11 desktop (for maintainer machines); the Linux column is one nightly run
on `ubuntu-latest`:

| Bench | Windows | Linux CI |
|---|---|---|
| push 12 256 fixture rows, retain 10 000 | 3.50 ms | 2.84 ms |
| read 10 000 lines sequentially | 2.62 ms | 1.92 ms |
| read 1 000 random lines (each decompresses its chunk) | 138.9 ms | 97.7 ms |
| read 20 480 spilled lines, memory fake / file ring | 7.87 / 8.07 ms | 5.77 / 5.81 ms |
| search 10 000 lines, literal / case-insensitive (target 15 ms, ceiling 30 ms) | 3.33 / 5.84 ms | 2.49 / 3.55 ms |

CI gate (docs/08 §8): the nightly job runs `cargo xtask bench --against HEAD~1`, which benches the
previous commit and the current one on the same runner in the same job (two interleaved rounds,
best median each) and fails above +10 % or above the 2x-target ceiling. On identical code it
measured -0.5 % to -0.1 % on all seven benches (run 45054066134), where comparing with numbers from
another run of the same runner class had differed by up to +18.9 %. The gate also failed as intended
on a doctored baseline (+270.8 %, exit 1).

Nightly (`nightly.yml`, run on `ubuntu-latest` from a temporary push-triggered copy of the
workflow, deleted afterwards; run https://github.com/Juandiazcar/Ferrum/actions/runs/45054066134):
fuzz `decode_chunk` 10 min, 50 912 728 runs, 0 crashes (cov 376, 251 corpus entries; earlier runs
did 74 347 460 and 34 716 106, runner speed varies 2x); Miri (unit tests and the single-line
property) green; ASan test run green; `cargo audit` green; benches vs previous commit green. Miri
cannot run the multi-thousand-line property tests in reasonable time (28 minutes without finishing),
so the workflow runs the smaller subset and says what is excluded.

Deviations / notes:
- Internal entries of `[workspace.dependencies]` carry `version = "0.1.0"` (cargo-deny rejects
  path-only entries); `cargo xtask release prepare` (WP-18) raises them with the workspace
  version, and so the manifests and lock files of `crates/*/fuzz`, which are workspaces of their own. `cargo hack` runs `--locked`, without `--no-dev-deps`.
- The fuzz package has its own committed `Cargo.lock`; `cargo fuzz run` has no `--locked`, so the nightly job
  runs `cargo fetch --locked` before it and `git diff --exit-code` on the lock after it.
- Spill I/O runs on the pushing thread; compression of full chunks runs wherever the owner calls
  `ChunkSealer::seal` (the worker in WP-06; ADR 0028 decision 8). The pending chunk costs at most
  two chunk buffers per session (`MAX_PENDING_CHUNKS` = 2, maintainer decision Q-26: 0.172 MB
  at most, 0.086 MB measured, 0.18 MB allowance in `docs/03` §2), reported as `MemoryReport::pending_bytes`.
- Search matches per row (a match spanning a soft wrap is not found here); regex is a
  `LineMatcher` implemented by the daemon (no regex dependency added).
- Column widths of wide characters are derived by the consumer from the stored scalars.

## Spike S2 Allocator (branch `spike/s2-allocator`, ADR 0016)

Throwaway harness in `spikes/s2-allocator/` (standalone package, `unsafe_code = "forbid"`, S1's
workload compiled in through `#[path]`): 10 sessions x (12 000 lines fed, 10 000 retained) in one
process, 10 s idle, then an external probe (Linux PSS from `smaps_rollup`, macOS `phys_footprint`
from `footprint -f bytes`, Windows Private Working Set from PDH `Get-Counter`). 3 runs per
allocator and OS plus 10 interleaved throughput rounds. Tables, method, reproduction and CI run
links: `docs/adr/0016-allocator-choice.md`.

| OS | Mean memory of the 10-session process, MB (system / mimalloc / jemalloc) | Decision |
|---|---|---|
| Linux (PSS, CI) | 8.350 / 21.831 / 9.675 (glibc + `MALLOC_ARENA_MAX=1`: 8.357; mimalloc with `MIMALLOC_ALLOW_THP=0`: 9.871) | system allocator |
| macOS (phys_footprint, CI) | 10.372 / 10.312 / 10.569 | mimalloc |
| Windows (Private WS, local / CI) | 8.800 / 10.547 and 8.928 / 10.648; jemalloc not applicable (MSVC) | system allocator |

- Throughput (S1 parse + encode, interleaved 10 rounds, mean lines/s) is within 10 % of the best for
  every candidate on every OS (worst: macOS system and mimalloc 3.8 % below jemalloc), so the
  `docs/03` §7 rule reduces to the lowest memory.
- mimalloc on Linux costs +13.5 MB: transparent huge pages (`AnonHugePages` 20 480 kB with THP
  `madvise`); with `MIMALLOC_ALLOW_THP=0` it is 9.871 MB.
- Back-to-back throughput on shared runners was noisier than the 10 % margin (identical binaries
  swapped order between two CI runs), hence the interleaved series; both are in the ADR.
- `MALLOC_ARENA_MAX=1` showed no effect, but the workload is single-threaded; purge/trim effects
  were not measured (they need `unsafe`). Both are left to the WP-08 gate.
- `docs/03` §2 slack rows not replaced (slack not isolable from whole-process numbers); no
  allowance or gate changed; no open question raised.

## Spike S3 Render pipeline (branch `spike/s3-render-pipeline`, ADR 0025)

Throwaway harness in `spikes/s3-render-pipeline/` (standalone package, product lint tables,
`unsafe_code = "forbid"`, clippy clean; `winit` 0.30.13, `softbuffer` 0.4.8, `swash` 0.2.10, `fontdb`
0.24.0, `tiny-skia` 0.12.0, `rfd` 0.18.0, JetBrains Mono 2.304 variable). Method, per-OS tables,
reproduction commands and CI run links: `docs/adr/0025-render-pipeline-measurements.md`. Windows 11
(i5-9400, local, real display) and CI run 45028410900 (Xvfb, headless weston, macOS runner; the
temporary workflow was deleted in the last commit). Three runs of everything.

| Item | Result (MiB for memory; ranges are the three runs) |
|---|---|
| Full repaint 200×60, typical mix (NFR-PERF-03, target 2.5 ms) | Windows 0.98–1.15 ms; Linux CI 0.66 ms; macOS 0.39–0.57 ms (clamped window, 146×40 cells only) |
| Full repaint 200×60, dense text (12 000 glyphs) | **Windows 2.64–2.88 ms (over 2.5 ms; Q-19: target kept, SIMD blitter required in WP-07)**; Linux CI 1.60–1.70 ms; macOS 0.79–0.83 ms (clamped) |
| 4-row damage frame (repaint + `present_with_damage`) | Windows 61–76 + 35–37 µs (full-rect present 0.78–0.80 ms); X11 34–71 + 0.3 µs; Wayland 34.5 + 2.8–2.9 µs; macOS 29–30 + 0.9–1.0 µs |
| `buffer_age` over the first four presents | Windows 0, 1, 1, 1; X11 0, 1, 1, 1; Wayland 0, 0, 2, 2 (double buffer); **macOS 0, 0, 0, 0 (contents undefined)** |
| Idle total at 1440×900 (spike only, no UI toolkit) | Windows 7.23 PWS; X11 7.93–8.11 PSS; Wayland 8.49–11.00 PSS; macOS 24.42–24.52 `phys_footprint` (window clamped to 1024×642) |
| Window surface | Windows 5.1 (one buffer); X11 2.6 PSS (4.94 mapped, shared with the X server); Wayland 5.0–7.5 PSS (two buffers, 9.9 mapped); 2880×1800 equivalent: Windows 19.8–19.9, X11 10.0 PSS, Wayland 29.7–29.8 PSS at idle |
| Process base (window created) | Windows 1.8, X11 4.6–4.7, Wayland 2.6–2.7, **macOS 10.6–10.7 (allowance 4.5; Q-20: unchanged, real-Mac run decides)** |
| Glyph cache, fonts | 10 032 B for 94 ASCII glyphs; font plus cache 0.26–0.88 resident (0.29 MiB file) |
| `tiny-skia` | rounded rect 4.5–9 µs, stroke 6.6–13 µs, gradient 30–50 µs, shadow tile 0.29–0.50 ms; binary +272–282 KB (+8.5 % Linux, +17.5–19.0 % Windows and macOS); tiles 0.84 MiB (0.64–1.28 resident delta) |
| `rfd` | binary +9 KB Windows, +109 KB Linux, +17 KB macOS; linked and unused: no measurable memory; Windows dialog open +6.2 to +6.4, still +5.0 to +5.1 six seconds after closing |

- `docs/03` §2 UI rows (process base, window surface, glyph cache, fonts, chrome tiles) now hold measured values; allowances and gates untouched.
- Decisions (ADR 0025): keep `tiny-skia` for chrome tiles only; native folder dialog through `rfd` run in a short-lived helper process, with the in-app path input as fallback (approved by the maintainer 2026-11-21, Q-06 extended); ADR 0006 validated as an architecture.
- **Over target, decided by the maintainer 2026-11-21 (no S3 question stays open):** Q-19, the target stays 2.5 ms on dense text and WP-07 must meet it with the SIMD blitter (spike scalar blitter: Windows 2.97–3.00 ms); Q-20, the macOS process-base allowance is unchanged and a real-Mac run of the spike (MV-S3-1) before WP-08 decides.
- ADR 0025 Consequences carry implementation requirements for WP-07/WP-08 (honor `buffer_age`, touch every pixel on the first frame, LRU for the glyph cache, X11 dev packages on the Linux build image).
- Not measured: HiDPI hardware (scale 1.0 everywhere), unclamped macOS window, idle CPU, Linux and macOS folder dialogs, real glyph working set (CJK, emoji, weights), a non-scalar blitter. Steps are in `docs/manual-verification.md` (MV-S3-1 to MV-S3-4).

## Spike S4 Windows PTY (branch `spike/s4-windows-pty`, ADR 0026)

Throwaway harness in `spikes/s4-windows-pty/` (standalone package, `unsafe_code = "forbid"`, only
`portable-pty` 0.9.0). Method, per-OS tables, reproduction commands and CI run links:
`docs/adr/0026-windows-pty-backend.md`. Measured on Windows 11 (build 26300, local), Windows Server
2025, Ubuntu and macOS CI (run 44977495884 of the refactored harness; the temporary workflow was deleted in the last commit).

| Item | Result |
|---|---|
| Spawn/echo (`cmd`, `powershell`, `pwsh`, `sh`, `bash`) | all work; marker 5-32 ms after input (cold `powershell.exe` on CI 1.4-2.27 s) |
| Exit codes | 0/3/255 exact in 12-36 ms; **exit 259 never reported** by `portable-pty` on Windows; `clone_killer().kill()` returns `Err` on success; Windows reader gets no EOF until the master is closed (Unix: at exit) |
| Resize | 0 errors in 39-49 resizes during a 16 MB flood, no loss; viewport-only repaint (225-324 bytes) after every resize, even same size; scrollback never re-emitted; child sees the new size |
| 64 MB output | ConPTY 5.2-6.5 MB/s (1.3 under load) flood, 0.6-0.9 MB/s `cmd /c type`; Ubuntu 36-59, macOS 34-61 MB/s; reader memory flat; no stalls (max gap 9-85 ms) |
| Startup | `portable-pty` sets `INHERIT_CURSOR`: the first and only bytes are `ESC[6n` until answered `ESC[1;1R`; no repaint of existing content at start |
| I/O model | reader handle hidden and synchronous: one blocking reader thread per session is forced with `portable-pty`; 0.08-0.12 MiB working set (0.11-0.15 MiB private) per session, plus one `conhost.exe` (0.5-0.8 MB) outside the process |
| Env/cwd | `TERM` inherited unless removed; `COLORTERM`/Unicode values reach the child; default cwd is the home directory |

- Decision (maintainer, 2026-11-21; ADR 0026 accepted): direct `windows-sys` ConPTY backend in `ferrum-pty` for Windows (audited `unsafe`), `portable-pty` kept for Linux/macOS; fallback to `portable-pty` plus the documented workarounds if the direct backend cannot pass the 25-test `PtyBackend` contract list (PT-01 to PT-25) on a supported Windows build. ADR 0008 Windows part validated as written (reader thread per session, 0.08-0.12 MiB working set each).
- `docs/11` §4 PTY bullet rewritten to the measured behavior (startup cursor query, no initial repaint, viewport-only repaint after every resize); Q-18 recorded as resolved in `docs/14` §2; R-04 mitigation updated (incl. the ConPTY throughput finding), R-05 likelihood Medium -> High (reason in the row). No question from S4 stays open; `docs/07` rows for `portable-pty`, `windows-sys` and the spike-only `anyhow` updated.
- The spike obeys the product lint policy (docs/05): `unsafe_code = "forbid"`, no `unwrap`/`expect`/`println!`, functions of at most 40 lines, modules per concept, clippy `-D warnings` and fmt clean. A one-off direct-API experiment needed `unsafe` and was removed; ADR 0026 keeps its results only as "Unverified exploratory notes (not evidence; WP-05 must prove)".
- Not verified: Windows before build 26100 (MV-S4-1 to 3 in `docs/manual-verification.md`), ARM64, the repaint against the reflowing `ferrum-vt` grid, close right after a fast exit with output still in the pipe.
- Next: WP-05 `ferrum-pty` implements the traits, the direct ConPTY backend and the contract suite.

## Spike S1 Memory model (branch `spike/s1-memory-model`, ADR 0024)

Throwaway harness in `spikes/s1-memory-model/` (standalone package, excluded from the product
workspace). Full tables, method and reproduction commands: `docs/adr/0024-scrollback-memory-model-measurements.md`.
Heap-measured with `dhat` 0.3.3 (no `unsafe` in the spike, `unsafe_code = "forbid"`), 12 000
lines fed, 10 000 rows retained and all verified by round trip, 3 seeds each, Windows 11,
i5-9400. Throughput comes from a second build without `dhat`.

| Measure | Result (seeds 1 / 2 / 3) |
|---|---|
| Raw encoded bytes per row | 75.32 / 74.95 / 75.23 (mixed) |
| LZ4 bytes per row (+ index 1.04) | 37.45 / 37.14 / 37.28 (mixed); 55.5 (prose); 75.0 (random) |
| LZ4 ratio | 2.02x mixed, 1.35x prose, 1.0x random (docs/03 expected 2.5-4x: not supported) |
| Per session, 10 000 rows, incl. live grid, bounded hot growth | 684 566 / 682 981 / 684 887 B mixed; about 852 000 prose; about 1 035 000 random |
| Naive 16-byte cells x 200 cols | 32 503 680 B (all seeds) |
| `alacritty_terminal` 0.26.0 | 51 234 147 B (all seeds), 24-byte cells |
| Parse + encode throughput (information) | 519 654 to 666 315 lines/s mixed (no `dhat`; alacritty_terminal 338 427 to 340 886) |

- Confirms ADR 0004 and 0005 (design of `docs/02` §3.2 round-trips; 47x to 75x smaller than the alternatives).
- `docs/03` §2 per-session scrollback rows now hold measured values; allowances and gates untouched.
- **Over allowance, not relaxed:** sealed chunks 0.52 MB (prose) and 0.70 MB (random) vs 0.45 MB, random-text per-session sum 1.03-1.04 MB vs 1.0 MB. Resolved by the maintainer decision Q-17 (2026-11-21, `docs/14` §2): keep all allowances and LZ4 unchanged; WP-01 re-measures with the product fixture generator and the WP-08 gate decides; over budget goes back to the maintainer with numbers.
- WP-01 requirement (ADR 0024 Consequences): the hot chunk uses bounded growth and stays at or below 0.10 MB (plain `Vec` growth measured 0.088-0.152 MB; bounded 0.086 MB).
- Not measured: real PSS/private working set, allocator headers and fragmentation (S2), real terminal corpora, zstd or larger chunks, Linux and macOS.

## Previous: WP-00 Repository bootstrap (branch `chore/repo-bootstrap`)

### Done
- Workspace `Cargo.toml` (from `docs/spec/templates/`), 12 skeleton crates under `crates/` (each with
  `//!` docs, lint header and README listing responsibility, allowed and forbidden dependencies),
  `xtask/`. `ferrum-daemon` has lib plus bin `ferrumd`; `ferrum-app` has bin `ferrum`;
  `ferrum-testkit` is `publish = false`.
- Templates copied to their real locations; `docs/spec/templates/` left untouched.
- `cargo xtask`: `setup`, `check` (and `--fast`), `check-deps` (rules in `xtask/deps-rules.toml`, 6 unit
  tests for the checker). `bench`, `memcheck`, `soak` are stubs that print "not implemented until
  WP-xx" (soak: WP-08) and exit with code 2; they never print numbers.
- GitHub Actions pinned by SHA (table in the PR and in `docs/07` §4); Rust is installed by the local
  composite action `.github/actions/setup-rust`, which reads the channel from `rust-toolchain.toml`.
- `deny.toml` reconciled with cargo-deny 0.22.0; `cargo deny check` passes.
- `audit.yml` (daily and on lockfile changes: cargo audit, cargo deny advisories and licenses); layout directories from `docs/04` §1 each with a purpose README.
- Docs: licenses, README, CONTRIBUTING, CODE_OF_CONDUCT, SECURITY, CHANGELOG, ADR 0001,
  `docs/manual-verification.md`, `typos.toml`.

### Decisions and deviations (read these)
- **ADR 0022 (maintainer approved 2026-11-21):** CI jobs arrive with the work package that creates what they measure: `nightly.yml` in WP-01, `memcheck --daemon-only` in WP-06, full `memcheck` plus the required `memcheck (linux)` check and the nightly soak job in WP-08, `release.yml` in WP-18. The audit of each of those WPs blocks its merge if the job is missing. Until then `cargo xtask memcheck`/`soak` exit 2 and print no numbers. See [`docs/adr/0022-ci-jobs-arrive-with-the-wp-that-creates-what-they-measure.md`](docs/adr/0022-ci-jobs-arrive-with-the-wp-that-creates-what-they-measure.md).
- **ADR 0023 (maintainer approved 2026-11-21):** `ferrum-daemon` may depend on `ferrum-platform` (traits only in the library; real implementations wired only in `ferrumd`'s `src/main.rs`). See [`docs/adr/0023-daemon-may-depend-on-platform.md`](docs/adr/0023-daemon-may-depend-on-platform.md).
- **unsafe lint:** `[workspace.lints.rust] unsafe_code = "forbid"` as in the template. A crate cannot
  inherit the workspace table and override one entry, so `ferrum-pty`, `ferrum-platform` and
  `ferrum-render` repeat the lint tables with `unsafe_code = "deny"` (`docs/05` §4). Keep them in sync.
- **`cargo xtask check` includes `machete` and `cargo hack`** because CI runs them (docs/06 §3 says
  "everything CI runs"). Missing tools fail the check; they are never skipped.
- **Unused workspace dependencies:** the template's `[workspace.dependencies]` is kept whole as the
  single source of versions; cargo's `unused_workspace_dependencies` lint is set to `allow`.
- **New dev-tool crates** `clap` 4.6.9 and `cargo_metadata` 0.23.1 (xtask only) and `toml` bumped to
  1.2.2, verified on crates.io 2026-11-21 and recorded in `docs/07`.
- **`git add --renormalize .`** produced no change (the index already held LF content), so there is no
  renormalize commit.
- **dtolnay/rust-toolchain** publishes no releases: pinned to the default-branch tip
  (`df2a88e9fe4098bad09cb42c3dec7187f15861fc`, 2026-11-15).

### Environment notes
- Toolchain 1.100.0 (the pin) installed via rustup; MSRV 1.97 is declared but not separately
  verified (no 1.97 toolchain was installed).
- Local machine is Windows 11. Smart App Control initially blocked freshly built executables (os error 4551); the maintainer disabled it, and `cargo xtask check` was re-run from a clean `target/` with no retries: all steps passed.
- `cargo-machete` could not be built in release mode locally (Application Control blocked a dependency build script), so it was installed with `--debug`.
  CI installs prebuilt tools via `taiki-e/install-action`.

### Open / next
- Next: spikes S1 to S4 and WP-01 (`ferrum-scrollback`).
- Branch protection (`docs/06` §5) is a GitHub setting for the maintainer.
- Measured numbers: none (no code to measure yet).
