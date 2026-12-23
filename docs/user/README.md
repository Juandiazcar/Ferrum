# docs/user

End-user documentation: install, quick start, projects, shortcuts, themes, FAQ and `compat.md` (deviations from xterm, docs/05 §9).

**Filled by:** WP-19 (documentation); `compat.md` grows with WP-02.

## Selection, clipboard and links

- **Selecting in a program that uses the mouse** (`htop`, `vim`, `tmux`): hold `Shift`. The mouse
  then selects text in Ferrum instead of reaching the program.
- **Programs and the clipboard** (OSC 52): by default a program can write the clipboard, and the
  status bar says so each time; it cannot read it, and a read gets no answer. Settings → Terminal
  → OSC 52 (`terminal.osc52` in `settings.toml`) changes it: `deny` ignores writes too, `ask` opens
  a dialog for each read. In that dialog *Cancel* has the keyboard. While you
  type, keys do nothing in it (only `Esc` denies at once): after one second without a key, `Tab` and
  `Enter` answer, and typing text denies. A read that arrives while a
  dialog, a menu or a rename is open is denied without asking.
- **Pastes that ask** (several lines, or over 1 MB): `Enter` confirms after half a second without a
  key. If the clipboard is slow and you are in a dialog, a menu or a rename when it arrives, nothing
  is pasted and the status bar says so.
- **Links**: `Ctrl`+click (`Cmd`+click on macOS) opens the link under the pointer, also in a
  program that uses the mouse. By keyboard, *Open link* (`Ctrl+Shift+Y` / `Cmd+Shift+Y`) picks the
  last link on the screen and, pressed again, the one before; `Enter` opens it and `Esc` cancels.
  A URL that wraps over rows is one link; if part of it is below the pane, scroll it into view.
- **Files with a line number** (`src/main.rs:12`) open in `$EDITOR`. The default command,
  `{editor} {file}`, opens the file at its start; to open it at the line, set
  `terminal.editor_command` to your editor's form, for example
  `["code", "--goto", "{file}:{line}:{col}"]`.
- **Linux: the clipboard may empty when Ferrum closes.** On Linux the program that copied keeps the
  text; once the Ferrum window exits, what was copied from it may be gone unless a clipboard
  manager runs on your desktop.
