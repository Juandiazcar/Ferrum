# ferrum-ui

**Responsibility:** minimal widget toolkit, layout engine, sidebar/titlebar/status bar, the
terminal pane, input mapping and theme application (`docs/02` §7).

**Status:** WP-08 core, WP-09 projects and sidebar, WP-10 splits, WP-11 selection, clipboard,
drops and links, WP-12 search, scrollbar and prompt navigation, WP-14 the export and import
dialogs, WP-13 the settings, the shortcut editor and the command palette.

| | |
|---|---|
| Allowed internal dependencies | ferrum-render, ferrum-proto, ferrum-config, ferrum-project |
| Must never depend on | ferrum-daemon, ferrum-pty, winit, softbuffer |
| External dependencies | `thiserror`, `unicode-width` (the width of IME composition characters) |
| `unsafe` | forbidden (`#![forbid(unsafe_code)]`) |

The crate is pure: it never opens a window, file or socket. `ferrum-app` turns windowing events
into [`UiEvent`]s, calls `WindowView::handle`, interprets the returned `Action`s (command
pattern) and gives `WindowView::paint` the window buffer.

## Model

- **Geometry and layout** (`geometry`, `layout`): logical pixels times the window's scale factor
  and the UI scale setting give physical pixels; everything saturates (1×1 and huge windows).
  `WindowLayout::compute` splits the window into titlebar (36 px, 38 px on macOS, none with the
  native titlebar), status bar (its height setting), sidebar (its width, 160–420 px, or the 48 px
  rail) and terminal area (`docs/09` §1), inside the 1 px border of a client-drawn normal window
  (`docs/09` §1.1); `resize_edge` finds the 6 px edge and corner hit areas of a client-drawn window
  on Linux and Windows (macOS resizes its native frame), `on_sidebar_grip` the sidebar's edge.
- **Theme** (`Theme`, `tokens`): resolved colors (the 256-color palette from the theme's 16 ANSI
  colors plus the xterm cube and gray ramp; the chrome colors, with the brand's secondary and
  tertiary text from the theme) and the values `docs/09` fixes, each a constant citing its clause
  (4 px spacing, 6 px radius, titlebar heights, control and resize widths, rail and sidebar
  bounds, 11–18 px type scale, weights 400–800). Sizes and tints the spec leaves open are the
  `appearance.chrome` settings (Q-30), read through the `Canvas`. The default theme, Ferrum Dark,
  is `assets/themes/ferrum-dark.toml`, compiled in; ANSI colors 1–15 are at least 4.5:1 on its
  background and black (color 0) at least 4.5:1 as text on colors 1–7, not on the background
  (`docs/09` §9; no color meets both, the maintainer's decision Q-43 of `docs/14`;
  tested).
- **Input** (`input`): platform-neutral key events; the legacy xterm encoding (application
  cursor and keypad modes, the keypad's Enter, F1–F20, modifier parameters, Alt as ESC, Ctrl
  codes) and the kitty keyboard protocol flags 1, 2, 4, 8 and 16 (disambiguate with the keypad's
  own codes, event types, alternate keys, all keys as escapes, associated text) per the modes the
  daemon reports, with the lock modifiers (Caps Lock, Num Lock) and the media, Hyper, Meta and
  `AltGr` keys. Mouse reports (X10, normal, button, any;
  legacy and SGR) and focus reports; alternate scroll.
- **Actions** (`Action`, `Command`, `COMMANDS`, `Keymap`): every user command of `docs/09` §7 with
  its `keybindings.toml` name, palette title and default chords per platform family (Ctrl+Shift
  on Linux/Windows, Cmd on macOS, `docs/11` §5; quick switch `Ctrl/Cmd+P` per FR-PROJ-006; the
  window menu `Alt+Space` on Linux/Windows); the user's bindings rebind or unbind (a chord naming
  an unknown key is logged and left unbound). Lookup falls back to the shifted symbol and to the
  US-layout key, so shortcuts work on other layouts.
- **Text input** (`TextInput`): one line with selection, clipboard (copy and cut return the text,
  paste asks the caller: `Action::CopyText`, `Action::PasteText` and `WindowView::paste_text`), single-level undo and IME preedit.
- **Terminal pane** (`terminal`): the viewport cache (the screen rows kept in the protocol's row
  encoding and only the rows on view decoded into render cells, live or scrolled back, about
  369 KB per 200×55 session against the 375 KB share of `docs/03` §2; history rows on view
  filled from `HistoryWindow` replies, whose `total` bounds the scroll, and asked for again when
  a reply moves the view back to the history's end; with a daemon below protocol 1.2, which
  never says where the history ends, the view stays on the live screen
  (`WindowView::set_protocol_minor`); split frames held until their last part; `Damage`
  scrolling), color resolution (palette, bold-is-bright on the normal default
  only, dim per `appearance.dim_text`, inverse, hidden, reverse video), the cursor (blinking only
  while the window is focused), and the
  `TerminalView` widget (grid from the pane and the padding settings, key/mouse/wheel/focus/IME,
  hollow cursor when unfocused, the IME composition drawn over the cursor row, damage-limited
  painting through `ferrum-render`'s `Painter`). Links (`terminal::links`, WP-11,
  `FR-TERM-016`): the OSC 8 hyperlinks of the rows (kept with each row's encoding and as runs of
  columns per decoded row, made only for rows that have links; each distinct URI of a row once, at
  most 16 KiB of them, `terminal::row_uris`), and the URLs and
  `path:line[:col]` written in the text (over the rows the daemon marks as soft-wrapped too, at
  most 32: one link, underlined on each), found under the pointer with buffers reused (no
  allocation until a link is found); the view keeps the hovered link and its target for the
  status bar, and underlines it while Ctrl (Cmd on macOS) is held; output that leaves the link
  under the pointer alone keeps it (compared in place, no allocation). *Open link*
  (`terminal::view::pick`, Q-54) picks the visible links by keyboard, from the last one back;
  `Enter` opens the one picked, and other keys, a click, the focus or new rows end the picking. The characters that cut a
  link out of the text are `terminal.link_characters`. Selection
  (`terminal::view::select`, WP-11, `FR-TERM-014`): the daemon holds it (protocol 1.4); the view
  sends where the mouse is (`Action::Select`: a start by cells, a word after two quick clicks on
  a cell, a line after three, a rectangle with Alt; Shift extends; a click that does not move
  clears) and paints the cells the daemon sends back (`DaemonMessage::Selection`) on the rows in
  view, clipped, scrolled with the history. It names the lines by their stable numbers, counted
  from the top row of the frame it shows (`DaemonMessage::ScreenTop`), so a click under fast
  output means the text under it. A drag past the top or bottom edge auto-scrolls one
  line a step (`Action::AutoScroll`, one wake-up at a time, `terminal.auto_scroll_ms`, none once
  the drag ends). Mouse reporting wins unless Shift is held.
- **Images** (`terminal::images`, `panes::images`, WP-15, `FR-TERM-012`, `FR-TERM-013`): with a
  daemon of protocol 1.6 and `terminal.images` on, the window says how large its cells are before it
  attaches a session, keeps the placements of each pane's session and asks for the pixels it lacks,
  one piece at a time for all panes, within its half of `performance.image_cache_mib`, placements and
  records included. An image is
  painted once it is complete; its cells stay the same when the font changes. A row blends at most
  four times its width, from the top image down; an opaque one hides those below.
- **Search** (`terminal::view::find`, `widgets::search_bar`, `window::search`, WP-12,
  `FR-TERM-015`): *Find* opens a bar at the pane's top right. The daemon searches (protocol 1.5);
  the view keeps the matches by stable line, tints them, shows the current one, and steps to the
  older (`Enter`, *Find next*) or newer (`Shift+Enter`, *Find previous*), wrapping. The toggles (case, regular
  expression) search again; an invalid expression is told from no match. While the session prints,
  the search is asked again at most every `terminal.search_refresh_ms` and keeps its place, or
  the nearest match when its own was evicted. A closed or emptied search is cancelled with an
  empty query.
- **Scrollbar and prompts** (`terminal::view::scrollbar`, `terminal::view::prompts`,
  `window::scrollbars`, WP-12, `docs/09` §5): a thin overlay in the pane's right padding, shown on
  scroll, hover and search and gone after `appearance.chrome.scrollbar_linger_ms` (one wake-up),
  with the matches and prompt marks; the thumb drags. While it is shown, output or a new screen
  asks for the marks again, one question at a time and at the pace of the search's refresh. *Previous/next prompt* puts the prompt on
  the view's first row; the chip brings a scrolled view back when output arrives.
- **Copy and paste** (`paste`, `quote`, `window::clipboard`, WP-11, `FR-UI-009` to
  `FR-UI-011`): *Copy* and *Paste*, smart copy (`terminal.smart_copy`: Ctrl+C copies a
  selection), Ctrl+V on Windows off the alternate screen (`docs/14` Q-51), copy-on-select, the primary
  selection on Linux (a mouse selection goes to it, the middle button pastes it), the Windows
  right-click (`terminal.right_click`), `ClipboardExtras` (`docs/11` §5). A paste is sent as
  `paste` decides: bracketed and sanitized (`docs/10` §3 item 2), or plain after a confirmation
  dialog for more than one line (`terminal.paste_confirmation`), a confirmation with the size
  over 1 MB (`docs/09` §12) (either encoded once confirmed, and closed with its session; no key but `Esc` counts until the keyboard was quiet, `overlay::confirm`; a paste that arrives while an overlay, a rename or a picking is open is not done, with a notice), refused over `terminal.paste_limit_mb` with the size and the limit.
  Paths are quoted per shell; cmd gets `%` and `!` outside its double quotes, caret-escaped (it
  expands variables inside them) and the backslashes before a quote doubled. Files dropped on a pane become
  `Action::DropOnPane`, which `ferrum-app` quotes per shell (`quote`, `docs/10` §3 item 5) and
  pastes. OSC 52 requests follow `terminal.osc52` (`docs/10` §3 item 4): writes with a notice
  unless denied, reads only under `ask` after the user allows them (*Cancel* has the keyboard; a
  newer read of the same clipboard takes the place of the one asked about, and a read never
  replaces an overlay or a rename: it stays denied). The status bar shows a notice until the next
  key or click, else the picked or hovered link's target; Ctrl/Cmd+click opens a link
  (`Action::OpenLink`). `tests/alloc_selection.rs`: a selection drag with its painting and the
  pointer moving over text, output while the pointer rests on a link, a picked link and an
  open search allocate nothing per frame.
- **Widgets** (`widgets`): the custom titlebar (mark, project, palette button, window controls,
  drag region, double-click, window menu), the sidebar (projects, sessions with status dots, the
  new-project button, the rail), the status bar (project, branch, cwd, session count, extension
  `StatusItem` slots for Phase 2, Ferrum's memory with the brand's 50-tick ruler, the refusal of
  a daemon of another protocol version with its restart offer). Every control and row has hover
  and pressed looks and a focus ring (`docs/09` §10); a row or control acts when released over
  itself.
- **Window** (`WindowView`, `UiEvent`): the composition. Pointer events go by region (resize edges
  first, then the sidebar's edge, dragged within 160–420 px and reported for `window.toml`), keys
  through the keymap then to the terminal, IME and focus to the terminal. The `focus_chrome`
  command (`Ctrl+Shift+F6`, `Cmd+F6` on macOS: Q-44) gives the keyboard to the chrome: Tab and
  Shift+Tab walk the palette button, the window controls, the sidebar rows, *New project* and
  the buttons of ended sessions and of the files set aside, Enter or Space acts, `Esc` or a click returns to the terminal (`FocusStop`,
  `WindowView::chrome_focus`). Painting
  repaints a chrome region only when its look differs from what the buffer of that age holds
  (`RegionHistory`) and returns the damage rectangles for `present_with_damage`.
- **Sidebar interaction** (WP-09, `widgets::sidebar`): a click toggles a group or focuses a
  session; a double-click (or `F2` on the focused session, or the menu's *Rename*) renames in
  place; a press that moves past `window.drag_threshold` drags a header (reorder) or a session
  (reorder or move to another project) with the 2 px accent drop line; the `…` button or a
  right-click opens the menu of a header or a session (`window/session_menu.rs`); a middle-click
  closes a session; a session item resting under
  the pointer for `window.tooltip_delay_ms` shows its tooltip (name, cwd, profile, PID, uptime).
  The paint path allocates nothing (`tests/alloc_sidebar.rs`).
- **Overlays** (WP-09, `overlay`): the project menu (with a second step for several roots and a
  confirmation before closing processes), the color/icon picker (the theme's ANSI colors, a hex
  field, an icon field), the new-project dialog (name prefilled from the first folder,
  directories with their branch or *not a folder*, *Choose folder(s)…* for the picker helper and
  a path field, color, icon, recipe presets and sessions) and the add-directory dialog, and the
  quick switch (`fuzzy` subsequence matching over projects and sessions). The empty state's card
  shows while there is no project. The overlays emit `Action`s carrying the `edit` values.
- **Sessions with no program** (`window/ended.rs`, `widgets::ended`, `panes/footer.rs`,
  `FR-SESS-006`, `docs/09` §12): the pane's colors, images and cursor are as dim as dim text
  (`appearance.dim_text`) and
  a card takes room below its rows, so it covers none: *Process exited (code N)* with *Restart* and
  *Close*, or why the shell did not start, its command, *Edit profile* and *Retry*. The
  `restart_session` command (`Ctrl+Shift+Enter`, `Cmd+Shift+R`) does the same; while a program runs
  the key is the program's. `edit_profile` (`Ctrl+Shift+F9`, `Cmd+Shift+O`) opens the settings at the
  profile of the focused session, ended or not.
- **Files set aside** (`window/set_aside.rs`, `widgets::set_aside`, `docs/02` §10, `docs/09` §12): a card
  at the bottom right of the panes names each file and its backup, up to four of them, with *Open
  backup folder* and *Dismiss* (`open_backup_folder`, `Ctrl+Shift+F7`; `dismiss_notice`,
  `Ctrl+Shift+F8`; with `Cmd` on macOS). It also names the sessions whose history could not be written
  to disk (`SessionEvent::SpillDisabled`), once each. Without the card the keys are the program's.
- **Running dot** (`window/spinner.rs`, `FR-UI-015`): the dot of a session that runs a command (marks
  of `OSC 133`) beats once a second with one timer, only in a focused window and while something of the dot can be seen; with animations off it
  only has the accent color. The progress of `OSC 9;4` is a chip in percent.
- **Export and import** (WP-14, `overlay::export`, `overlay::import`, on `overlay::page`: rows of
  text, fields and buttons walked with Tab, that scroll when they do not fit, by wheel, focus or Page Up and Page Down; `docs/09` §8):
  *Export to a file* asks for the file and the contents, without terminal history unless chosen,
  and says which; *Import from a file* opens the archive, shows what it holds and what of it can run
  something or loosen a protection (`import/contents.rs`), asks where the folders that are not
  here are, and merges, or replaces after a confirmation that names what is
  lost. They emit `Action::Transfer`; `WindowView::transfer_finished` takes the outcome, a
  status-bar notice when the dialog was closed; both say what applies when. `Chords` tells an
  import which chords are taken here.
- **Settings** (WP-13, `overlay::settings`, `strings::settings`, `docs/09` §8): one table (`GROUPS`)
  gives each setting its key, label, help and kind; the pages, the search, the resets and the shortcut
  editor come from it, and a test fails when the model has a setting the table lacks. A change is
  checked by the model, applied and handed to the owner as a `SettingsRequest`; a list goes with the value
  it was seen with, and `WindowView::refresh_settings` shows what is really in force. The command palette
  is the quick switch over `COMMANDS`. Both are built on opening and dropped on closing.
- **Closing and bell** (WP-13): `overlay::close` asks what becomes of running sessions;
  `window::bell` flashes a pane for `BELL_PULSE`.
- **Panes** (WP-10, `layout::panes`, `panes`, `window/pane_*.rs`, `docs/09` §4): the shown
  project's split tree (`Model::layout`; without one the focused session alone) as one
  `TerminalView` per pane, laid out by a pure geometry (`layout::panes`: ratio per mille of the
  extent minus the 1 px divider, 4 px hit areas, 10 × 3-cell minimum), attached at their grid
  size (`Action::AttachSession`) and detached when they go or a zoom hides them (their rows
  dropped, `docs/03` §3 rule 2); daemon messages reach their session's pane, keys the focused
  one. A click or the *Focus pane* arrows move the focus, and a focus change ends a zoom on
  another pane; *Split right/down* asks for a session (`SplitPane`) or answers that the pane
  cannot hold two: the border shakes inside the padding (`shake_offset`, `shake_ms`, one
  `Action::Animate` wake-up a step; with no padding it shows the danger color for those steps)
  or, with animations off or reduced motion, turns the danger
  color until the next input, with no timer; a divider shows the accent when hovered or dragged,
  a drag previews the ratio and stores it on release (`SaveLayout`), two clicks that did not
  move it equalize, as `equalize_panes` does; `resize_pane_*` moves a divider by
  `pane_resize_cells` and stores when the key is released; *Zoom pane* fills the area;
  the pane under the pointer, or a zoomed one, shows a `…` for its session's menu
  (`window/pane_more.rs`);
  `swap_pane_*`; `move_pane_*` puts the focused pane beside its neighbour; a sidebar session
  dragged over a pane outlines the half (within `drop_edge_percent` of an edge) or the whole pane
  it lands on (`PlacePane`), and a cancelled drag drops nothing. Divider drags, focus changes,
  divider hover, drop zones and the shake allocate nothing per frame (`tests/alloc_panes.rs`).
- **Strings** (`strings`): every user-facing string, English, whole phrases with placeholders
  (`docs/09` §11).

## Tests

Unit tests in every module, the terminal view headless (`terminal/view/tests.rs`: input,
resizes, mouse, wheel, focus, IME), the viewport cache (`terminal/viewport/tests.rs`), the window
logic headless (`window/tests.rs`: titlebar controls,
double-click, resize edges, sidebar clicks, keymap then terminal, wheel, IME, damage-limited
painting into a buffer with the embedded font), round trips of the key and mouse encodings
(`input/tests.rs`, `docs/08` §6 item 4), the sidebar and its overlays (`widgets/sidebar/tests.rs`,
`window/sidebar_tests.rs`, the overlay modules: rename, drag and drop, menus, dialogs, quick
switch, tooltip, empty state), `tests/alloc_frame.rs` (`dhat`, `harness = false`): 0 allocations
over 100 steady-state frames of damage applied and painted, and `tests/alloc_sidebar.rs`: 0
allocations over 100 frames of sidebar hover and 100 of a drag; the panes (`layout/panes/tests.rs`:
geometry; `panes/tests.rs`: attach and routing, focus; `window/pane_tests.rs`: `AC-UI-01` split, resize, zoom,
swap, drops, Q-40's chords and no two default chords alike; `window/pane_zoom_tests.rs`: the
zoom ends on each focus path, hidden panes detached; `window/pane_flow_tests.rs`: the shake and
the text, transitions off, a cancelled drag, a
drag then a click, hover under an overlay, moving a pane, a held resize key) and
`tests/alloc_panes.rs`: 0 allocations over 100 frames each of a divider drag, focus changes,
divider hover, drop zones and the shake.

The authoritative edge table is `docs/spec/docs/04-repository-structure.md` §2, enforced by
`cargo xtask check-deps` from `xtask/deps-rules.toml`.
