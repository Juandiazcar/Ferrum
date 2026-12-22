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

## Search, prompts and shell integration

- **Find** (`Ctrl+Shift+F` / `Cmd+F`): the search starts at the newest match. `Enter` and *Find
  next* (`Ctrl+Shift+F3` / `Cmd+G`) go to older matches; `Shift+Enter` and *Find previous*
  (`Ctrl+Shift+F2` / `Cmd+Shift+G`) to newer ones. `Ctrl+Shift+A` (`Cmd+Opt+C`) matches case and
  `Ctrl+Shift+R` (`Cmd+Opt+R`) reads the text as a regular expression. `Esc` closes it. The count is of
  the newest 1 024 matches; `+` says there are more. In a line of more than 64 KiB a match longer
  than 4 KiB can be missed or cut in two, and the bar does not say so.
- **Jump between prompts**: `Ctrl+Shift+Up` / `Down` (`Cmd+Up` / `Down`). `Ctrl+Shift+M`
  (`Cmd+End`) goes back to the bottom.
- **Shell integration** reports the directory and marks prompts in bash, zsh, fish and PowerShell.
  Ferrum loads it when it starts the shell and never edits your startup files. To turn it off,
  set `shell_integration = false` in the shell's profile in `settings.toml`. A profile with
  arguments of its own (other than login) starts without it, and so do shells inside `ssh` or
  `tmux`: there, prompt jumps have nothing to go to.
