# FAQ

## Memory and speed

**How much memory does Ferrum use?** The goal is less than 50 MB for the window and the background
process together, with 10 sessions of 10 000 lines each. Measured on 2026-12-23 on an Apple M2 with
macOS, in a 1440 x 900 window at scale 1: 40.7 to 40.8 MB; what was added since then has not been measured yet. The programs you run in the sessions are not
part of it. The status bar shows the current value.

**Does that hold for any window?** No. **A very large window may not fit under 50 MB**, whatever the
sessions hold, because the picture of the window itself takes memory:

| Window, in physical pixels | One picture |
|---|---|
| 1440 x 900 | 5.2 MB |
| 1920 x 1080 | 8.3 MB |
| 2880 x 1800 (1440 x 900 on a Retina or 200 % display) | 20.7 MB |
| 3840 x 2160 | 33.2 MB |

The system can keep two or more of them: two are 66.4 MB at 3840 x 2160, before anything else. Each more window adds its
own; a second one added 6 to 16 MB in the same measurement.

**What can I change to use less?** A smaller window, fewer *Scrollback lines*, a smaller *Image cache* and
*Glyph cache*. See [Settings](settings.md#performance--memory).

**Does it use the graphics card?** No. Ferrum draws with the processor.

## Sessions

**Do my programs survive closing the window?** Yes, if you choose *Keep running*. They run in a background
process, `ferrumd`.

**And restarting the computer?** No. Projects, panes and folders come back, each session with a new shell
in its last folder. Running programs and their history are gone.

**When does the background process end?** When it has no session and no window for 10 seconds
(`performance.daemon_exit_grace_secs`).

**Are older lines written to disk?** By default only past 50 000 lines per session, which needs a larger
scrollback than the default 10 000. They go to a file that only your user can read, deleted when the
background process ends.

## Privacy

**Does Ferrum send anything?** One thing: at most once a day it asks GitHub whether there is a new version. The
request carries Ferrum's version, your system and your processor type, and GitHub sees your address, as with any
request. There is no telemetry. To turn it off: Settings → Updates → *Check automatically*. More in
[Updates](install.md#updates).

**What is in the logs?** Problems and events, never terminal text, commands or paths. The two files,
`ferrum.log` and `ferrumd.log`, are in the [window state folder](install.md#where-ferrum-keeps-its-files).

## Problems

**A program does not get a key.** Ferrum uses that key. See
[Keys that a program needs](terminal.md#keys-that-a-program-needs).

**I cannot select text in `vim`, `htop` or `tmux`.** Hold `Shift` while you drag.

**My settings are gone.** Ferrum puts a file it cannot use aside, as `settings.toml.bad-...`, starts with the
defaults and shows a card that says so: *Open backup folder* takes you to it. Correct the file and rename it back
while Ferrum is closed.

**The session says *The shell did not start*.** The card has the system's reason and the command. *Edit profile* opens
the settings where the command is; then *Retry*.

**In Windows PowerShell a line I pasted does nothing.** Rarely, Windows does not notice a line that arrives just
as the prompt appears. It is not lost: press any key and it runs. It was seen where PowerShell starts with *Cannot
load PSReadline module*, in programs that had been started from PowerShell 7. If you see that message and opened
Ferrum from PowerShell 7, try opening it from the Start menu; if Ferrum was already running, also run *Restart
daemon* from the command palette, which ends every session.

**`Cmd+Opt+Esc` opens *Force Quit*.** That is macOS, and Ferrum cannot have those keys; `Ctrl+Shift+Esc` is likewise the Task Manager's on Windows. Choose others: see
[Keys that a program needs](terminal.md#keys-that-a-program-needs).

**The check for updates finds nothing.** There is no finished version yet, so with the channel *Stable*
*Check now* says that yours is the newest version. Release candidates are in *Beta*.

**Is there a light theme?** No, only dark ones in this version.

**Programs on a server behave oddly over `ssh`.** Ferrum uses the common `xterm-256color` description, so
nothing has to be installed there. Shell integration does not reach the server.

**How do I report a bug?** Open an issue with what *Diagnostics* copies (Settings → Performance & memory).
Report security problems in private: [SECURITY.md](../../SECURITY.md).
