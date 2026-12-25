# assets/shell-integration

Shell integration scripts for bash, zsh, fish and PowerShell (FR-SESS-005): OSC 7 reports the
working directory, OSC 133 marks prompt, input, output and exit status. They never edit the user's
startup files, and they keep the user's prompt, hooks, key bindings and exit status: the user's own
hooks and prompt still see the status of the last command. An empty line marks no command (bash
before 4.4 cannot tell one). In a shell profile, `shell_integration = false` turns them off.

| File | Shell | How `ferrum-pty` loads it |
|---|---|---|
| `ferrum.bash` | bash | `--rcfile`; it loads `~/.bashrc` (or the login files) itself |
| `zshenv.zsh` | zsh | written as `.zshenv` in a private `ZDOTDIR`; it restores the user's `ZDOTDIR` first |
| `ferrum.fish` | fish | `--init-command`, after the user's configuration |
| `ferrum.ps1` | PowerShell 5.1 and 7 | inline with `-NoExit -EncodedCommand` (never a script file) |

**Added by:** WP-05 (`ferrum_pty::shell_integration`, which compiles them in). WP-12 builds prompt
navigation on top of the marks.

**Tests:** `crates/ferrum-testkit/tests/shell_integration/` runs each script in the real shell
through a PTY, with a private `HOME`. A shell that is not installed is skipped with a message,
unless `FERRUM_TEST_SHELLS` names it (CI names every shell its runners have).

How each script stays out of the way:

- **bash**: the marks, the status and the directory are expansions in `PS1` (and `PS0`), so no
  command of ours runs at a prompt and the user's `DEBUG` and `ERR` traps, `$?`, `PIPESTATUS` and
  `$_` are as without Ferrum. The last entry of `PROMPT_COMMAND` puts the marks back when a theme
  set `PS1` anew. The end mark goes before the space a prompt ends with: bash 5.3 draws a prompt
  with non-ASCII text twice when it ends in an invisible sequence. Without the `promptvars` option
  no status is reported. bash-preexec works loaded before or after. Limits: with a `DEBUG` trap of
  the user and a theme that sets `PS1` at every prompt, only the prompt mark and the directory are
  reported, and Ctrl+L takes that mark away; with `functrace` on top, nothing is. In bash 5.3 a
  prompt with non-ASCII text and no space at its end, or a space after a backslash, is still drawn
  twice, on the same row and with the same marks. After a list of completions bash prints the prompt
  again on a new row, and both rows are marked. When the window gets wider under a prompt longer
  than a row, the cursor may be drawn a few columns too far left until the next prompt, as in a
  plain bash whose prompt has colors on two rows.
- **zsh**: hooks and a line-editor hook print the marks and `PS1` is never changed, so a theme that
  rewrites it last (powerlevel10k) and the prompt options do not matter. `clear-screen` runs the
  widget there was (the shell's, the user's, a theme's) and marks the prompt again; a widget of the
  user on Ctrl+L is wrapped too when its code says `clear`.
- **fish**: the prompt mark and its end are printed around the user's `fish_prompt`, which fish
  calls alone to draw the prompt again (Ctrl+L).
- **PowerShell**: `prompt` and `PSConsoleHostReadLine` call the user's own; the script is taken out
  of the history at the first prompt.
