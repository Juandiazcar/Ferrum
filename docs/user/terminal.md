# Working in the terminal

## Selection, clipboard and links

- **Select** by dragging; a double-click takes a word, a triple click a line. Hold `Alt` for a
  rectangle and `Shift` to extend. Selecting text needs the mouse.
- **Copy** is `Ctrl+Shift+C` / `Cmd+C` and **paste** `Ctrl+Shift+V` / `Cmd+V`. On Linux a selection is
  also pasted with the middle button. On Windows a right-click copies the selection or pastes, and
  `Ctrl+V` pastes too, except in full-screen programs. *Smart copy*, off by default, makes `Ctrl+C` copy
  when text is selected.
- **Selecting in a program that uses the mouse** (`htop`, `vim`, `tmux`): hold `Shift`. The mouse
  then selects text in Ferrum instead of reaching the program.
- **Programs and the clipboard** (OSC 52): by default a program can write the clipboard, and the
  status bar says so each time; it cannot read it, and a read gets no answer. Settings → Terminal
  → *Clipboard access* (`terminal.osc52` in `settings.toml`) changes it: `deny` ignores writes too, `ask` opens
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
- **Dropped files** are pasted as quoted paths, and an image in the clipboard is saved to a private file
  whose path is pasted. That file is removed after 24 hours, or when the background process ends.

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
  edit the shell's profile in Settings → Shells & profiles. A profile with
  arguments of its own (other than login) starts without it, and so do shells inside `ssh` or
  `tmux`: there, prompt jumps have nothing to go to.
- **Command marks**: with it, the dot of a session in the sidebar beats while a command runs. Any shell or program
  can send the marks itself (OSC 133, `A` to `D`).
- **Progress**: a program that reports it (OSC 9;4) has its percentage beside the session's name in the sidebar.
  Progress without a number shows nothing. Try it with `printf '\033]9;4;1;42\007'`; `printf
  '\033]9;4;0\007'` removes it.

## Images

- **What works**: programs that show images with the kitty graphics protocol, sixel or iTerm2's
  inline images (PNG only) show them in the terminal, for example `kitten icat --transfer-mode
  stream`, `chafa` and `img2sixel`. Images scroll with the text, stay in the history and are still there
  after *Restart*. They are gone when the background process ends.
- **Memory**: images take none until the first one. All of them together stay under
  `performance.image_cache_mib` (3 MiB; Settings → Performance & memory); past it, the ones used
  longest ago disappear, and an image larger than its share is shown less sharp.
- **Large images**: with the default 3 MiB one image may send 1 MiB of data, about a PNG photo of
  900 x 900 pixels or 512 x 512 uncompressed ones; a larger one is not shown. Make the photo
  smaller, or raise the setting: the limit is a third of it.
- **Off**: Settings → Terminal → *Images*; programs are then told that images are not
  supported.
- **Flicker**: a program that updates the screen in steps (synchronized output) is shown only
  between steps, at most `performance.sync_hold_ms` later.

## Keys that a program needs

If a program wants a key that Ferrum uses, turn on *Pass keys through to the terminal*: every key goes to the
program, except the shortcut that turns it off again. It is for one window, and Ferrum shows no sign of it.

- **Linux**: `Ctrl+Shift+Esc`, and the same to turn it off.
- **Windows**: `Ctrl+Shift+Esc` is also how Windows opens its Task Manager, and Ferrum has not been tried
  with it there. Choose other keys in Settings → Keybindings.
- **macOS: the default does not work.** macOS keeps `Cmd+Opt+Esc` for *Force Quit*, so Ferrum never sees
  it. **Choose another shortcut first**, in Settings → Keybindings. You can also turn the mode on in the command
  palette, but without a shortcut of your own no key turns it off: click *Search or run a command...* in the
  titlebar and choose it again. With the system's titlebar, which has no such box, click *Settings* in the
  sidebar and choose a shortcut there.
- While it is on, `Cmd+Q`, `Cmd+H` and the other keys of the menu bar are the program's too. The menu
  still works with the mouse.

To free one key for good, [change the shortcut](shortcuts.md#change-them).

## Secure Keyboard Entry (macOS)

*Ferrum → Secure Keyboard Entry* in the menu bar keeps other apps from reading what you type while a Ferrum
window has the keyboard. It is off each time Ferrum starts.
