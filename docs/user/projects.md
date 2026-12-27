# Projects, sessions and windows

A **project** is a name, one or more folders, its sessions and the way they are arranged. A **session**
is a shell, or another program, that runs in the background process: it goes on when you close the
window.

## Projects

- **New project**: `Ctrl+Shift+N` / `Cmd+Shift+N`, *+ New project* in the sidebar, or a folder dropped
  on the sidebar. Choose the folders, the name, a color, an icon (one character) and a startup recipe.
- **Switch**: click it, `Ctrl+P` / `Cmd+P` for the quick switch, or `Ctrl+Alt+Down` / `Ctrl+Cmd+Down` for
  the next one. A project without sessions opens with its recipe, or with one session in its first
  folder.
- **Project menu**: right-click it, press its `...`, or `Shift+F10`. It has *New session*, *Rename*, *Change
  color/icon*, *Add directory*, *Open directories in new session*, *Duplicate layout*, *Close all sessions* and
  *Remove project*. Removing a project ends its sessions and never touches its folders.
- **Git branch**: the status bar shows the branch of the active session's folder. Ferrum reads it from
  the repository's files and runs no `git`.
- **Without a project**: *Quick terminal* keeps its sessions in a project called *Scratch*, in your home
  folder.

## Sessions

- **New**: `Ctrl+Shift+T` / `Cmd+T`, in the project's first folder. *New sessions start in* (Settings →
  Projects) can make it the folder of the active session.
- **Go to one**: `Ctrl+Tab` for the next, `Alt+1` to `Alt+9` / `Cmd+1` to `Cmd+9` by its place.
- **Session menu**: right-click it in the sidebar, or press its `...` there or at the top right of its pane,
  which shows while the pointer is over the pane (`Ctrl+Shift+F10` / `Cmd+Shift+F10` for the active one). It has what can be done with that session
  and its pane, with the shortcuts: *Zoom pane*, *Split right*, *Split down*, *Find*, *Rename*, *Hide pane* and
  *Close session*.
- **Rename**: `F2` or a double-click. Until then a session has the title its program sets.
- **Move**: drag it to another place, to another project or into a pane.
- **Close**: `Ctrl+Shift+W` / `Cmd+W`, or a middle click in the sidebar. This ends its program.
- **Details**: rest the pointer on it to see its folder, profile, process number and running time.
- **Edit its profile**: `Ctrl+Shift+F9` / `Cmd+Shift+O` opens the settings at the shell profile it starts with.

## When a program ends

The session stays, with its text dimmed, and a card below the text says what happened:

| The card says | What you can do |
|---|---|
| *Process exited (code 3)*, *Process killed* or *Session failed* | *Restart* or *Close* |
| *The shell did not start*, with the reason and the command | *Edit profile*, then *Retry* |

![A pane whose program ended](../images/ended.png)

*Restart* and *Retry* are also `Ctrl+Shift+Enter` / `Cmd+Shift+R`. The new program starts in the session's last
folder, below the text of the one before; only after *Session failed* does it start with an empty screen. The
command of a startup recipe is not typed again.

If the background process itself goes away, the panes keep their text under *Reconnecting...* and take no
keys. Ferrum starts it again, and the sessions come back as after a restart of the computer.

## Panes

- **Split** right with `Ctrl+Shift+D` / `Cmd+D` and down with `Ctrl+Shift+E` / `Cmd+Shift+D`, or drop a
  session on the edge of a pane. Dropped on the center, it changes places with the one there.
- **Resize**: drag the line between two panes, or `Ctrl+Shift+Left`, `Right`, `Home`, `End` /
  `Ctrl+Cmd+Shift+arrows`. `Ctrl+Shift+G` / `Ctrl+Cmd+Shift+E` makes them equal.
- **Zoom** the pane with the keyboard, and back: `Ctrl+Shift+Z` / `Cmd+Shift+Enter`. While it is zoomed
  its `...` stays on screen: *Show all panes* is there.
- **Hide** a pane with `Ctrl+Shift+F5` / `Cmd+Shift+H` or its session's menu: the others take its space, its
  program goes on and it stays in the sidebar. To have it back, *Show beside the others* in that menu puts it
  right of the active pane, and a drag puts it where you like. A click shows it in place of the active pane,
  which is then the hidden one. The last pane does not hide.
- A pane has at least 10 columns and 3 rows. One too small to split shakes instead.

## Startup recipes

A recipe is the list of sessions a project opens with when it has none: their names, folders, shell
profiles and commands. *New project* offers *None*, *One terminal* and *Front + back*, two sessions for
you to complete. Change a recipe later in Settings → Projects → *Startup recipes*. The command is typed
into the shell when it starts, so the shell stays when the command ends.

![The new-project dialog](../images/new-project.png)

## What comes back, and when

| | Programs | History | Projects, panes, folders |
|---|---|---|---|
| Window closed with *Keep running* | go on | kept | kept |
| Computer restarted, *Restart daemon*, or the background process stopped | end | lost | kept: each session starts a new shell in its last folder |

## Several windows

- **Title**: a window is called `<project> - Ferrum` in the taskbar, the Dock and the system's window list, or
  `Ferrum` without a project.
- **New window** (`Ctrl+Shift+S` / `Cmd+N`, or the command palette): each window shows one project. The
  new one shows the project you used last that no window shows, or none if all of them are shown. It
  starts no session by itself.
- **Open projects in a new window**: Settings → Window → *Open projects in*. A project chosen in the
  sidebar, the quick switch or the recent projects then opens beside the one you have.
- **One project, one window**: choosing a project that a window shows brings that window to the front. On
  Wayland a program cannot do that: the desktop marks the window instead. *Next project* and *Previous
  project* pass over the projects of the other windows.
- **Settings** changed in one window apply in all. An export or import runs in one window at a time.
- **Closing one of several windows** asks nothing and ends no session. Ferrum starts again with one window.
- **Closing the last window** with sessions running asks whether to keep them running or end them.
  Settings → Window can answer that for good.
- **Quit Ferrum** (`Cmd+Q` on macOS, the command palette elsewhere) closes every window and asks the same
  once. When macOS itself ends Ferrum (*Quit* in the Dock, a logout) nobody is asked: the sessions go on,
  unless the setting is *Never*. If they could not be ended then, Ferrum says so when you open it again.
