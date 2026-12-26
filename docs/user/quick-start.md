# Quick start

1. **Start `ferrum`** ([Install](install.md)). The first time it shows *Create your first project*.
2. **Create a project**: press *Choose folder(s)...*, choose the folder you work in, and *Create*. A
   terminal opens in it. If you only want a shell, choose *Quick terminal (no project)*.
3. **Open more sessions**: `Ctrl+Shift+T` / `Cmd+T`. They are listed under the project, on the left.
4. **Split the view**: `Ctrl+Shift+D` / `Cmd+D` to the right, `Ctrl+Shift+E` / `Cmd+Shift+D` down.
   `Alt+arrows` / `Cmd+Opt+arrows` move between panes.
5. **Go anywhere**: `Ctrl+P` / `Cmd+P`, part of a project's or session's name, `Enter`.
6. **Run any command**: `Ctrl+Shift+P` / `Cmd+Shift+P`. The palette lists all that do
   something on your system.
7. **Close the window**: Ferrum asks whether to keep the sessions running. With *Keep running* they
   are as you left them, history included, when you start `ferrum` again.

![A project with two panes](../images/panes.png)

## The window

- **Sidebar** (left): projects and their sessions. The dot of a session is gray at the
  prompt and beats while a command runs. It changes color when the session wrote something you have not
  seen, when its bell rang and when it failed. A program that ended shows its exit code. `Ctrl+Shift+B` / `Cmd+B` makes the sidebar narrow.
- **Panes** (center): the sessions of the project you see.
- **Status bar** (bottom): project, git branch, folder, number of sessions and the memory Ferrum uses,
  window and background process together.

## Good to know

- In a program that uses the mouse, hold `Shift` to select text.
- Copy is `Ctrl+Shift+C` / `Cmd+C` and paste `Ctrl+Shift+V` / `Cmd+V`.
- Everything can be changed in the settings: `Ctrl+,` / `Cmd+,`.

Next: [Projects, sessions and windows](projects.md) and [Keyboard shortcuts](shortcuts.md).
