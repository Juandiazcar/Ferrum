# Moving to another computer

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
- **Imported settings and shortcuts apply at once**; shells, profiles and scrollback are for new
  sessions, the imported ones too. Imported themes are in Settings → Appearance.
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
