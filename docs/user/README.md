# docs/user

End-user documentation: install, quick start, projects, shortcuts, themes, FAQ and `compat.md` (deviations from xterm, docs/05 §9).

**Filled by:** WP-19 (documentation); `compat.md` grows with WP-02.

[Installing and updating Ferrum](install.md)

## Selection, clipboard and links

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

## Images

- **What works**: programs that show images with the kitty graphics protocol, sixel or iTerm2's
  inline images (PNG only) show them in the terminal, for example `kitten icat --transfer-mode
  stream`, `chafa` and `img2sixel`. Images scroll with the text and stay in the history.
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

## Settings, themes and shortcuts

- **Open the settings** with *Settings*, the last row of the sidebar, or `Ctrl+,` (`Cmd+,` on macOS). The box at the top looks in every section, by
  name, description or keys. `Tab` goes through the controls, and `Esc` clears the search, then closes.
- **A change applies at once** and is saved; if it cannot be, Ferrum says so and takes it back. Shells, profiles, scrollback and limits are for new
  sessions. *Reset section* and *Reset all* ask for a second press.
- **Command palette** (`Ctrl+Shift+P` / `Cmd+Shift+P`): type part of a command's name, `Enter` runs it.
- **Themes**: choose one in Appearance. *Import theme* (Import / Export) reads a color file of
  Alacritty (TOML or YAML), iTerm2 (`.itermcolors`), Windows Terminal (a scheme or its
  `settings.json`), Kitty (`.conf`) or base16. The file may have at most 256 KiB. Ferrum has dark
  themes only: a light one is refused.
- **Text that is hard to read**: *Minimum contrast* moves its color toward white or black. 1, the
  default, leaves the colors of programs alone; 4.5 suits most text.
- **Shortcuts** (Keybindings): choose one and press the new keys; `Esc` cancels. If the keys already do
  something else, Ferrum says what and asks before it takes them, also when they are a control key
  that programs use, such as `Ctrl+C`. *Import* and *Export* read and
  write the shortcuts as a file.
- **Closing the last window** with sessions running asks whether to keep them running or end them. *Window*
  can answer that for good. *Quit Ferrum* (`Cmd+Q` on macOS, else in the command palette) closes every window and
  asks the same once. When macOS itself ends Ferrum (*Quit* in the Dock, a logout) nobody is asked: the sessions go on,
  unless the setting is *Never*. If they could not be ended then, Ferrum says so when you open it again.
- **Menu bar** (macOS): an item is grey when it has nothing to act on. While all keys go to the program
  (the *pass-through* mode; macOS takes its `Cmd+Opt+Esc`, so choose another shortcut in Settings) `Cmd+Q` and the
  others are the program's too; the menu still works with the mouse. *Secure Keyboard Entry*, in the *Ferrum* menu, keeps other apps from reading what you type while Ferrum is in
  front. It is off each time Ferrum starts.
- **Titlebar**: Window chooses Ferrum's or the system's. On X11 with a tiling window manager Ferrum uses the system's by
  itself. On Windows 11 the snap menu does not show over the maximize button of Ferrum's titlebar: use `Win+Z`,
  drag the window to an edge, or choose the system's.
- **Option as Alt** (macOS, Terminal): the Option keys you choose send `Alt` to programs; the others type accents and
  symbols.
- **Startup recipes** (Projects): choose a project to change the sessions it opens with when it has
  none, their folder, profile and command. The projects shown last are above them, one click away.
- **Ligatures** (Appearance): off until you turn them on for the font in use. Each font keeps its own
  choice, and the character under the cursor shows as it is.
- **Bell**: Terminal chooses a flash, a flash with a sound, or nothing. There is no sound on Wayland.
- **Updates**: *Check automatically*, the channel and *Check now*; see [Installing and updating](install.md).

## Several windows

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

## Moving to another computer: export and import

- **Export** (`Ctrl+Shift+X` / `Cmd+Shift+E`) writes one `.ferrum` file with your settings and
  keybindings, themes, and projects with their layouts. Terminal history is left out unless you
  choose it: it can include passwords and other secrets shown in a terminal. Images are never
  exported. An export never replaces a file.
- **Import** (`Ctrl+Shift+I` / `Cmd+Shift+I`) opens such a file and shows what it holds before
  anything changes. *Merge* adds what is missing and keeps yours where both have something;
  *Replace* takes the archive's version. If a project's folder is not on this computer, the dialog
  asks where it is. A shortcut whose keys already do something else here is left out of a merge,
  and the dialog says how many were.
- **Look before you import a file someone gave you.** The dialog lists what it would bring that can
  run a program or loosen a protection, where it differs from what you have: the programs of
  profiles, their variables and start folders, the default profile, the editor command, the
  commands projects type when they open, the protections of pastes (asking before several lines,
  bracketed paste) when it turns them off, the clipboard policy, the links that open, where pasted
  images go and the check for updates. `Page Up` and `Page Down` scroll the list. A long value is
  cut, and the line says how many characters are not shown: do not import what you cannot read
  whole, unless you trust who sent it.
- **Imported settings and shortcuts apply at once**; shells and profiles, scrollback and limits are for
  new sessions, the imported ones too. Imported themes are in Settings → Appearance.
- **Replacing closes the open sessions** with their programs. The dialog says how many first.
- **Backups**: what an import replaced is kept in `backup-...` directories in Ferrum's own
  configuration and data directories; the dialog shows where. Ferrum never deletes them: remove
  them yourself when you no longer need them.
- An import that fails changes nothing. When the background process (the daemon) goes away in the
  middle, the import is finished or undone as a whole at once. If that is not possible yet (Ferrum
  itself was stopped, or the disk stays full), the dialog says so and the next start or the next
  import does it.
- **What you change in between is never deleted.** If an import has to be undone and you edited a
  file or made a project meanwhile, your version is moved to a `changed-...` directory in Ferrum's
  configuration or data directory, and what you had before the import comes back. Copy what you
  want from there and remove the directory. The dialog tells you when it knows; an import undone at
  the next start is only noted in the log, so look for the directory after one.
- The archive is not encrypted.
