# Settings

Open them with *Settings* at the bottom of the sidebar, or `Ctrl+,` / `Cmd+,`. The box at the top looks in
every section, by name, description or keys. `Tab` goes through the controls; `Esc` clears the search,
then closes.

A change applies at once, in every window, and is saved; if it cannot be saved, Ferrum says so and takes
it back. Shells, profiles and scrollback are for new sessions. *Reset section* and *Reset all* ask for
a second press.

![Settings](../images/settings.png)

## The file

Everything is stored in `settings.toml`, in the
[configuration folder](install.md#where-ferrum-keeps-its-files). The settings window is the usual way to
change it; the keys below are for those who prefer the file. Write only what differs from the default:

```toml
schema_version = 1

[appearance]
font_size = 14.0

[terminal]
scrollback_lines = 20000

[[shells.profiles]]
name = "fish"
command = "fish"
```

Ferrum reads the file when it starts. If it is not valid, a value out of its range included, Ferrum
renames it to `settings.toml.bad-...` and starts with the defaults. A card at the bottom right names the
file and its copy, with *Open backup folder* (`Ctrl+Shift+F7` / `Cmd+Shift+F7`) and *Dismiss*
(`Ctrl+Shift+F8` / `Cmd+Shift+F8`). The same happens with the files of
the shortcuts, the projects and the window state.

## Appearance

| Setting | Key | Default | Values | What it does |
|---|---|---|---|---|
| Theme | `appearance.theme` | `Ferrum Dark` | a theme's name | Colors of the terminal and the window. |
| Project color tint | `appearance.project_tint` | `false` | `true`, `false` | Tints the terminal background slightly with the color of its project. |
| Minimum contrast | `appearance.minimum_contrast` | 1 | 1 to 21 | Moves text toward white or black until it is this readable (1 leaves colors alone, 4.5 suits most text). |
| Font | `appearance.font_family` | `JetBrains Mono` | a font's name | The monospaced font of the terminal and the window. While it is the default, a theme can bring its own. |
| Font size | `appearance.font_size` | 13 | 6 to 72 | Size of the terminal text in points. While it is the default, a theme can bring its own. |
| Line height | `appearance.line_height` | 1 | 0.8 to 2 | Height of a line, as a multiple of the font's own. |
| Letter spacing | `appearance.letter_spacing` | 0 | -2 to 10 | Pixels added between characters. |
| Bold as bright | `appearance.bold_is_bright` | `false` | `true`, `false` | Shows bold text in the bright version of its color. |
| Dim text | `appearance.dim_text` | 66 | 10 to 90 | How strong faint text and ended sessions are, in percent of their color. |
| Ligatures | `appearance.ligature_fonts` | not set | list of font names | Joins characters such as -> into one sign in the font in use. Not with letter spacing. |
| Subpixel text | `appearance.lcd_text` | `false` | `true`, `false` | Sharper text on low-resolution LCD screens, with slight color fringes. |
| Cursor style | `appearance.cursor_style` | `block` | `block`, `underline`, `bar` | Shape of the cursor until a program asks for another. |
| Cursor blink | `appearance.cursor_blink` | `true` | `true`, `false` | Lets the cursor blink while the window has the keyboard. |
| Blink time | `appearance.cursor_blink_ms` | 600 | 100 to 2000 | Milliseconds the cursor stays shown or hidden. |
| Cursor color | `appearance.cursor_color` | not set | `#rrggbb` | A color such as #e8590c. Empty uses the theme's. |
| Side padding | `appearance.padding_x` | 8 | 0 to 64 | Pixels between the terminal text and the sides of its pane. |
| Top padding | `appearance.padding_y` | 6 | 0 to 64 | Pixels between the terminal text and the top and bottom of its pane. |
| Sidebar width | `appearance.sidebar_width` | 248 | 160 to 420 | Pixels. Dragging the sidebar's edge changes it for this window only. |
| Sidebar density | `appearance.sidebar_density` | `comfortable` | `comfortable`, `compact` | Height of the sidebar's rows. |
| UI scale | `appearance.ui_scale` | 100 | 75 to 200 | Size of the window's own text and buttons, in percent. The terminal text keeps its size. |
| Animations | `appearance.animations` | `true` | `true`, `false` | Short transitions, never longer than 120 ms. |
| Reduced motion | `appearance.reduced_motion` | `false` | `true`, `false` | Nothing moves, whatever the setting above says. |
| Status bar height | `appearance.chrome.status_bar_height` | 24 | 16 to 64 | Pixels. |
| Bar button height | `appearance.chrome.button_height` | 24 | 16 to 36 | Pixels, for buttons inside a bar. |
| Row height | `appearance.chrome.row_height` | 28 | 20 to 48 | Pixels of a sidebar row with comfortable density. |
| Compact row height | `appearance.chrome.row_height_compact` | 24 | 18 to 48 | Pixels of a sidebar row with compact density. |
| Session indent | `appearance.chrome.item_indent` | 24 | 0 to 64 | Pixels a session sits to the right of its project. |
| Dot size | `appearance.chrome.dot_size` | 8 | 4 to 16 | Pixels of the status dots and project colors. |
| Focused pane border | `appearance.chrome.focus_border` | 1 | 1 to 2 | Pixels of the border around the pane with the keyboard. |
| Focus ring | `appearance.chrome.focus_ring` | 2 | 1 to 4 | Pixels of the ring around the control with the keyboard. |
| Window button glyphs | `appearance.chrome.control_glyph` | 10 | 6 to 20 | Pixels of the signs on the window's buttons. |
| Project arrow | `appearance.chrome.disclosure_arrow` | 8 | 4 to 16 | Pixels of the arrow that folds a project. |
| Memory ruler tick | `appearance.chrome.ruler_tick` | 2 | 1 to 4 | Pixels of a tick in the status bar's memory ruler. |
| Sidebar grip | `appearance.chrome.sidebar_grip` | 4 | 2 to 16 | Pixels at the sidebar's edge that start a resize. |
| Scrollbar width | `appearance.chrome.scrollbar_width` | 6 | 2 to 16 | Pixels. |
| Scrollbar time | `appearance.chrome.scrollbar_linger_ms` | 1000 | 200 to 10000 | Milliseconds the scrollbar stays after a scroll. |
| Dialog width | `appearance.chrome.dialog_width` | 520 | 360 to 960 | Pixels. |
| Search bar width | `appearance.chrome.search_width` | 420 | 280 to 960 | Pixels. |
| Hover tint | `appearance.chrome.hover_tint` | 12 | 0 to 50 | Percent of the text color on a button under the pointer. |
| Row hover tint | `appearance.chrome.row_hover_tint` | 8 | 0 to 50 | Percent of the text color on a sidebar row under the pointer. |
| Selection tint | `appearance.chrome.selected_tint` | 16 | 0 to 60 | Percent of the accent color on what is selected. |
| Search match tint | `appearance.chrome.match_tint` | 35 | 10 to 80 | Percent of the theme's yellow on search matches. |
| Project tint strength | `appearance.chrome.project_tint` | 8 | 1 to 30 | Percent of the project's color on the terminal background, with the project tint on. |
| Shake distance | `appearance.chrome.shake_offset` | 4 | 1 to 16 | Pixels a pane moves when it is too small to split. |
| Shake time | `appearance.chrome.shake_ms` | 120 | 30 to 120 | Milliseconds that movement lasts. |

## Terminal

| Setting | Key | Default | Values | What it does |
|---|---|---|---|---|
| Scrollback lines | `terminal.scrollback_lines` | 10000 | 0 to 1000000 | Lines each new session keeps above the screen. |
| Scroll speed | `terminal.scroll_speed` | 3 | 1 to 20 | Lines per step of the mouse wheel. |
| Drag scroll time | `terminal.auto_scroll_ms` | 50 | 10 to 500 | Milliseconds per line while a selection is dragged past the edge. |
| Search refresh | `terminal.search_refresh_ms` | 250 | 50 to 5000 | Milliseconds between two searches of new output while the search bar is open. |
| Copy on select | `terminal.copy_on_select` | `false` | `true`, `false` | Copies text as soon as it is selected. |
| Smart copy | `terminal.smart_copy` | `false` | `true`, `false` | Ctrl+C copies when text is selected, and interrupts the program otherwise. |
| Paste confirmation | `terminal.paste_confirmation` | `true` | `true`, `false` | Asks before pasting several lines into a program that would run each one. |
| Paste limit | `terminal.paste_limit_mb` | 3 | 1 to 3 | Largest paste sent, in MB. |
| Bracketed paste | `terminal.bracketed_paste` | `true` | `true`, `false` | Tells programs that ask for it which text was pasted. |
| Word characters | `terminal.word_characters` | `-_.~/:@` | text | Signs a double-click takes as part of a word, besides letters and digits. |
| Right-click (Windows) | `terminal.right_click` | `copy_or_paste` | `copy_or_paste`, `report` | What a right-click on a terminal does. |
| Clipboard access (OSC 52) | `terminal.osc52` | `write_only` | `deny`, `write_only`, `ask` | Whether programs may use the clipboard. Reading is refused unless you choose Ask to read. |
| Bell | `terminal.bell` | `visual` | `visual`, `audible`, `off` | What a program's bell does. |
| Bell attention | `terminal.bell_urgency_hint` | `false` | `true`, `false` | A bell asks for attention in the taskbar or Dock while the window is in the background. |
| Program titles | `terminal.use_program_title` | `true` | `true`, `false` | Names a session after the title its program sets, until you rename it. |
| Option as Alt (macOS) | `terminal.option_as_alt` | `none` | `none`, `left`, `right`, `both` | Which Option key works as Alt instead of typing special characters. |
| Kitty keyboard protocol | `terminal.kitty_keyboard` | `true` | `true`, `false` | Lets programs that ask for it tell more keys apart. |
| Title reporting | `terminal.title_reporting` | off | cannot be changed | Programs cannot read the window title: it could be used to type commands for you. |
| URL schemes | `terminal.url_schemes` | `http`, `https`, `mailto`, `file` | list of texts | Links that open on a click, such as https mailto. |
| Editor command | `terminal.editor_command` | `{editor}`, `{file}` | list of texts | Runs when a file path is clicked: {editor} is $EDITOR, {file}, {line} and {col} the place. |
| Link delimiters | `terminal.link_characters.delimiters` | `` "'<>`\| `` | text | Signs that end a link. |
| Signs before a link | `terminal.link_characters.leading` | `([{` | text | Left out at the start of a link. |
| Signs after a link | `terminal.link_characters.trailing` | `.,;:!?)]}` | text | Left out at the end of a link. |
| Images | `terminal.images` | `true` | `true`, `false` | Shows the images programs send. |
| Image cache | `performance.image_cache_mib` | 3 | 1 to 64 | MB of images kept. |
| Paste images | `terminal.paste_images` | `true` | `true`, `false` | Saves an image from the clipboard and pastes the path of its file. |
| Pasted images folder | `terminal.clips_dir` | not set | text | Where those files are saved for a day. Empty uses a private folder, emptied sooner. |

With `terminal.osc52` at `write_only`, the default, a program that tries to read the clipboard gets no
answer; `ask` is the value that asks you.

**Option as Alt** (macOS): the Option keys you choose send `Alt` to programs; the others type accents and
symbols.

Of the scrollback, only the lines past *Lines in memory* (Performance & memory) are on disk. When they
cannot be written, a full disk for example, a card at the bottom right names the session once: from then
on it keeps in memory what fits there and drops its oldest lines.

## Shells & profiles

| Setting | Key | Default | Values | What it does |
|---|---|---|---|---|
| Default profile | `shells.default_profile` | not set | a profile's name | What a new session runs. |
| Your profiles | `shells.profiles` | not set | see below | Programs you can start in a session. Changes apply to new sessions. |

Without a default profile, a new session runs your login shell: on Linux and macOS `$SHELL`, on Windows
PowerShell 7, else Windows PowerShell, else `cmd`. Ferrum offers the shells it finds on the computer as
profiles. Each profile, a `[[shells.profiles]]` entry, has:

| Setting | Key | Values | What it does |
|---|---|---|---|
| Name | `name` | text | Shown in lists; sessions refer to the profile by it. |
| Command | `command` | text | The program, by name or full path. |
| Arguments | `args` | list of texts | Separated by spaces; put quotes around one that has spaces. |
| Environment | `env` | `NAME = "value"` table | NAME=value, separated by spaces; put quotes around a value that has spaces. |
| Start folder | `cwd` | text | A full path, used when the project's folder does not exist. |
| Icon | `icon` | text | A character shown next to the name. |
| Shell integration | `shell_integration` | `true`, `false` | Lets bash, zsh, fish and PowerShell tell Ferrum the current folder and where prompts are. |

## Projects

| Setting | Key | Default | Values | What it does |
|---|---|---|---|---|
| Restore last layout on launch | `projects.restore_last_layout` | `true` | `true`, `false` | Opens a project with the panes it had. |
| New sessions start in | `projects.new_session_root` | `first_root` | `first_root`, `focused_session_root` | The folder of a new session in a project with several. |
| Recent projects | `projects.recent_projects` | 10 | 0 to 50 | How many of the projects opened last are listed below. |
| Startup recipe sessions | `projects.limits.max_recipe_sessions` | 32 | 1 to 256 | Most sessions a startup recipe opens. |
| Folders | `projects.limits.max_roots` | 16 | 1 to 64 | Most folders of one project. |
| Sessions | `projects.limits.max_sessions` | 256 | 1 to 1024 | Most sessions of one project. |
| Name length | `projects.limits.max_name_chars` | 128 | 16 to 1024 | Most characters of a project or session name. |

A limit below what a project has takes nothing from it: only adding is refused, and the status bar says why.

The same section lists the recent projects and the [startup recipes](projects.md#startup-recipes).

## Keybindings

See [Keyboard shortcuts](shortcuts.md#change-them).

## Window

| Setting | Key | Default | Values | What it does |
|---|---|---|---|---|
| Titlebar | `window.titlebar` | `custom` | `custom`, `native` | Ferrum's own, or your system's. On X11 a tiling window manager always gets the system's: Custom has no effect there. |
| Sidebar on launch | `window.sidebar` | `expanded` | `expanded`, `collapsed` | How the sidebar opens. |
| Open projects in | `window.open_project_in` | `current_window` | `current_window`, `new_window` | Where a project opens when this window shows another one. A window that shows it already comes to the front. |
| Keep sessions on close | `window.keep_sessions_on_close` | `ask` | `ask`, `always`, `never` | Whether sessions keep running after the last window closes. Ask does so while any runs. |
| Project | `window.status_bar.project` | `true` | `true`, `false` | The project's name. |
| Git branch | `window.status_bar.branch` | `true` | `true`, `false` | The branch of the active session's folder. |
| Folder | `window.status_bar.cwd` | `true` | `true`, `false` | The active session's folder. |
| Session count | `window.status_bar.session_count` | `true` | `true`, `false` | How many sessions run. |
| Double-click time | `window.double_click_ms` | 500 | 100 to 2000 | Milliseconds between the two clicks. |
| Tooltip delay | `window.tooltip_delay_ms` | 500 | 100 to 5000 | Milliseconds the pointer rests on a session before its details show. |
| Drag distance | `window.drag_threshold` | 4 | 1 to 32 | Pixels a pressed pointer moves before it drags. |
| Pane resize step | `window.pane_resize_cells` | 1 | 1 to 50 | Cells a pane's edge moves per press of a resize shortcut. |
| Split zone | `window.drop_edge_percent` | 25 | 10 to 45 | Percent of a pane, from each edge, where a dropped session splits it. |

**Titlebar**: on X11, Ferrum uses the system's by itself with a tiling window manager (i3, bspwm, awesome and
others) or one that does not let programs move their windows, whatever the setting says. On Windows 11 the
snap menu does not show over the maximize button of Ferrum's titlebar: use `Win+Z`, drag the window to an
edge, or choose the system's.

## Performance & memory

| Setting | Key | Default | Values | What it does |
|---|---|---|---|---|
| Max FPS | `performance.max_fps` | `60` | `30`, `60`, `120`, `auto` | Most frames per second a session sends. |
| Synchronized output | `performance.sync_hold_ms` | 150 | 10 to 1000 | Longest time in milliseconds a program may hold back its drawing. |
| Show live memory in status bar | `window.status_bar.memory` | `true` | `true`, `false` | Memory of the window and the sessions together. |
| Lines in memory | `performance.spill_threshold_lines` | 50000 | 1024 to 1000000 | Older lines of a new session go to a private file on disk. |
| Disk per session | `performance.spill_disk_cap_mib` | 256 | 16 to 4096 | Most MB of lines one new session keeps on disk. |
| Glyph cache | `performance.glyph_cache_mib` | 3 | 1 to 64 | MB of drawn characters kept. |
| Image cache | `performance.image_cache_mib` | 3 | 1 to 64 | MB of images kept. |
| Background process | `performance.daemon_exit_grace_secs` | 10 | 1 to 3600 | Seconds it waits with no session and no window before it ends. |

*Diagnostics* copies the version, the system and memory sizes for a bug report; *Log* opens Ferrum's log.
Neither holds terminal text or paths.

## Import / Export

| Setting | Key | Default | Values | What it does |
|---|---|---|---|---|
| Files | `import_export.max_entries` | 10000 | 100 to 100000 | Most files in an archive. |
| Size | `import_export.max_total_mib` | 5184 | 64 to 65536 | Most MB an archive holds once unpacked. |

See [Moving to another computer](moving.md). *Config folder* opens the folder with your files.

## Updates

| Setting | Key | Default | Values | What it does |
|---|---|---|---|---|
| Check automatically | `updates.check_automatically` | `true` | `true`, `false` | Looks for a new version at most once a day. It is used from the next start on. |
| Channel | `updates.channel` | `stable` | `stable`, `beta` | Which versions are offered. Beta: also those not finished yet. |

*Check now* looks for a new version too, but Ferrum asks at most once in 24 hours, whoever asks: sooner,
it shows the last result and when the next check is possible. After a change of channel it may say that
only the other channel was checked. What is sent, and how to go back:
[Updates](install.md#updates).
