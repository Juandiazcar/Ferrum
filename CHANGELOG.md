# Changelog

All notable changes to Ferrum. Format based on Conventional Commits.

## [1.0.0-rc.1] - 2026-12-27


### Added
- **scrollback:** Encode, chunk, spill and search scrollback lines ([#10](https://github.com/Juandiazcar/ferrum/pull/10)) [FR-TERM-011, FR-TERM-015, NFR-REL-01]
- **xtask:** Implement bench with criterion baselines ([#15](https://github.com/Juandiazcar/ferrum/pull/15)) [NFR-PERF]
- **scrollback:** Stream history out and keep oversized lines counted ([#37](https://github.com/Juandiazcar/ferrum/pull/37)) [FR-TERM-010, FR-TERM-011]
- **vt:** Add cell, color, row, hyperlink and grapheme building blocks ([#38](https://github.com/Juandiazcar/ferrum/pull/38)) [FR-TERM-002, FR-TERM-003]
- **vt:** Add the ring grid, row edits and damage tracking ([#39](https://github.com/Juandiazcar/ferrum/pull/39)) [FR-TERM-003, FR-TERM-004]
- **vt:** Add the terminal core with printing, cursor and history ([#40](https://github.com/Juandiazcar/ferrum/pull/40)) [FR-TERM-001, FR-TERM-003, FR-TERM-004, FR-TERM-011, FR-TERM-020]
- **vt:** Add the parse front end, SGR, DEC modes and alt screen ([#41](https://github.com/Juandiazcar/ferrum/pull/41)) [FR-TERM-002, FR-TERM-004, FR-TERM-005, FR-TERM-006, FR-TERM-007, FR-TERM-009, FR-TERM-020]
- **vt:** Add the OSC set and release unused hyperlink ids ([#42](https://github.com/Juandiazcar/ferrum/pull/42)) [FR-TERM-009, FR-TERM-020, FR-TERM-016]
- **vt:** Add device reports, DCS handling and the kitty keyboard stack ([#43](https://github.com/Juandiazcar/ferrum/pull/43)) [FR-TERM-001, FR-TERM-008, NFR-SEC-01, FR-TERM-020]
- **vt:** Add resize with streaming reflow of screen and history ([#44](https://github.com/Juandiazcar/ferrum/pull/44)) [FR-TERM-010, AC-TERM-02]
- **vt:** Add the selection model with word, line and block selection ([#45](https://github.com/Juandiazcar/ferrum/pull/45)) [FR-TERM-014]
- **vt:** Pass the imported Alacritty reference tests ([#46](https://github.com/Juandiazcar/ferrum/pull/46)) [FR-TERM-020, AC-TERM-01]
- **scrollback:** Seal full history chunks on a worker thread ([#55](https://github.com/Juandiazcar/ferrum/pull/55)) [NFR-PERF-02]
- **config:** Add the settings model and a versioned TOML store ([#57](https://github.com/Juandiazcar/ferrum/pull/57)) [FR-DATA-001, FR-DATA-004, FR-UI-007, NFR-REL-01, FR-SESS-005, FR-UI-008, FR-UI-014, FR-TERM-016, FR-TERM-018, FR-TERM-019, FR-UI-011, FR-UI-018]
- **config:** Add the .ferrum export and import archive ([#58](https://github.com/Juandiazcar/ferrum/pull/58)) [FR-DATA-002, FR-DATA-003, AC-DATA-01]
- **project:** Add the project model, layouts and startup recipes ([#59](https://github.com/Juandiazcar/ferrum/pull/59)) [FR-PROJ-001, FR-PROJ-002, FR-PROJ-003, FR-PROJ-005, FR-PROJ-007, AC-DATA-01]
- **project:** Read the branch from .git/HEAD without a git library ([#60](https://github.com/Juandiazcar/ferrum/pull/60)) [FR-PROJ-004, FR-DATA-004]
- **proto:** Add the row encoding for damage ([#65](https://github.com/Juandiazcar/ferrum/pull/65)) [FR-TERM-002, FR-TERM-003, FR-TERM-009, NFR-REL-01]
- **proto:** Add the messages, framing, versioning and golden vectors ([#66](https://github.com/Juandiazcar/ferrum/pull/66)) [NFR-SEC-01, NFR-REL-01, FR-SESS-001, FR-SESS-002, FR-SESS-006, FR-TERM-014, FR-TERM-015, FR-PROJ-001, FR-PROJ-003, FR-PROJ-005, FR-UI-002]
- **pty:** Add the PtyBackend traits, contract suite and fake backend ([#62](https://github.com/Juandiazcar/ferrum/pull/62)) [NFR-PORT-01, NFR-MEM-01, FR-SESS-006, FR-SESS-007]
- **pty:** Add the Unix and ConPTY backends ([#63](https://github.com/Juandiazcar/ferrum/pull/63)) [FR-SESS-006, NFR-PORT-01]
- **pty:** Add the shell integration bootstrap files ([#64](https://github.com/Juandiazcar/ferrum/pull/64)) [FR-SESS-005, NFR-SEC-01, FR-SESS-006, FR-SESS-007, NFR-PORT-01]
- **proto:** Add search results and the failed session state ([#90](https://github.com/Juandiazcar/ferrum/pull/90)) [FR-TERM-015, NFR-REL-01]
- **pty:** Watch child exits without a thread or a timer ([#91](https://github.com/Juandiazcar/ferrum/pull/91)) [FR-SESS-006, NFR-PERF-06, FR-SESS-009, NFR-PERF-04]
- **platform:** Add the daemon directories, lock and IPC endpoint ([#92](https://github.com/Juandiazcar/ferrum/pull/92)) [NFR-SEC-01, FR-SESS-003, FR-SESS-004, NFR-MEM-03]
- **config:** Add the daemon exit grace setting ([#93](https://github.com/Juandiazcar/ferrum/pull/93)) [FR-SESS-003]
- **daemon:** Add the session manager, event loop and ferrumd ([#94](https://github.com/Juandiazcar/ferrum/pull/94)) [FR-TERM-010, FR-TERM-015, FR-SESS-001, FR-SESS-002, FR-SESS-003, FR-SESS-006, FR-SESS-008, FR-SESS-009, NFR-REL-01, NFR-SEC-01]
- **xtask:** Measure the daemon with memcheck --daemon-only ([#96](https://github.com/Juandiazcar/ferrum/pull/96)) [NFR-MEM-01, NFR-PERF-04]
- **render:** Load the embedded and system fonts and compute cell metrics ([#99](https://github.com/Juandiazcar/ferrum/pull/99)) [FR-TERM-003, FR-UI-013]
- **config:** Add the LCD text setting ([#108](https://github.com/Juandiazcar/ferrum/pull/108)) [FR-UI-007]
- **render:** Add the glyph cache, fallback fonts and SIMD blit kernels ([#100](https://github.com/Juandiazcar/ferrum/pull/100)) [FR-TERM-003, FR-UI-013, NFR-PERF-03]
- **render:** Draw box drawing, block elements and powerline glyphs ([#101](https://github.com/Juandiazcar/ferrum/pull/101)) [FR-TERM-004]
- **render:** Paint cell grids with row hashing and damage rects ([#102](https://github.com/Juandiazcar/ferrum/pull/102)) [NFR-PERF-03, FR-TERM-003, FR-TERM-004, FR-TERM-014, FR-TERM-017, FR-UI-013]
- **render:** Add rounded-rect and shadow chrome tiles ([#104](https://github.com/Juandiazcar/ferrum/pull/104)) [FR-UI-012]
- **ui:** Add geometry, the window layout and the Ferrum Dark theme ([#120](https://github.com/Juandiazcar/ferrum/pull/120)) [FR-UI-012, FR-UI-014, FR-UI-005, FR-UI-001, FR-UI-013, FR-TERM-002]
- **ui:** Encode keys, mouse and focus per terminal mode ([#121](https://github.com/Juandiazcar/ferrum/pull/121)) [FR-TERM-005, FR-TERM-008]
- **ui:** Add the action system and the text input widget ([#122](https://github.com/Juandiazcar/ferrum/pull/122)) [FR-UI-006, FR-UI-014, FR-PROJ-006, FR-UI-016, FR-UI-009]
- **ui:** Add the viewport cache and the terminal view ([#123](https://github.com/Juandiazcar/ferrum/pull/123)) [FR-TERM-003, FR-TERM-002, FR-TERM-005, FR-TERM-008, FR-TERM-017, FR-UI-016, NFR-MEM-01, NFR-PERF-06]
- **ui:** Add the titlebar, sidebar, status bar and window view ([#124](https://github.com/Juandiazcar/ferrum/pull/124)) [FR-UI-001, FR-UI-005, FR-UI-012, FR-UI-013, FR-UI-014, FR-UI-016, NFR-PERF-01]
- **app:** Wire the walking-skeleton window to the daemon ([#125](https://github.com/Juandiazcar/ferrum/pull/125)) [FR-SESS-003, FR-UI-005, NFR-SEC-01, FR-UI-001, FR-UI-012, FR-UI-013, FR-UI-016, FR-TERM-008, FR-SESS-001, FR-SESS-002, FR-PROJ-004, NFR-PERF-06]
- **project:** Mark the synthetic Scratch project ([#130](https://github.com/Juandiazcar/ferrum/pull/130)) [FR-PROJ-001, FR-UI-001]
- **proto:** Add the sidebar's project messages as protocol 1.3 ([#131](https://github.com/Juandiazcar/ferrum/pull/131)) [FR-PROJ-002, FR-PROJ-007, FR-UI-001, FR-UI-002, FR-UI-018]
- **daemon:** Serve the sidebar's project messages ([#132](https://github.com/Juandiazcar/ferrum/pull/132)) [FR-DATA-001, FR-DATA-004, FR-PROJ-007, FR-PROJ-002, FR-UI-001, FR-UI-002, AC-PROJ-01]
- **config:** Add the sidebar's tooltip delay, drag threshold and dialog width ([#133](https://github.com/Juandiazcar/ferrum/pull/133)) [FR-UI-001, FR-UI-003, FR-PROJ-006]
- **ui:** Add the sidebar's project and session interactions ([#134](https://github.com/Juandiazcar/ferrum/pull/134)) [FR-UI-001, FR-UI-002, FR-UI-003, FR-UI-014, FR-PROJ-002, FR-PROJ-006, FR-PROJ-007, AC-UI-01]
- **app:** Send the sidebar's project actions and open the empty state ([#135](https://github.com/Juandiazcar/ferrum/pull/135)) [FR-PROJ-002, NFR-PERF-06, FR-PROJ-003, FR-PROJ-004, FR-PROJ-006, FR-PROJ-007, FR-UI-001, FR-UI-003, FR-UI-018]
- **project:** Edit layouts: split, replace, swap, remove, ratios, equalize ([#148](https://github.com/Juandiazcar/ferrum/pull/148)) [FR-PROJ-005, FR-UI-004]
- **config:** Add the pane resize step, the shake and the drop zones ([#149](https://github.com/Juandiazcar/ferrum/pull/149)) [FR-UI-004]
- **ui:** Lay out split panes ([#155](https://github.com/Juandiazcar/ferrum/pull/155)) [FR-UI-004]
- **ui:** Show the project's layout as split panes ([#150](https://github.com/Juandiazcar/ferrum/pull/150)) [FR-UI-004, FR-TERM-017, AC-UI-01]
- **ui:** Split panes from the window, refused with a shake ([#156](https://github.com/Juandiazcar/ferrum/pull/156)) [FR-UI-004, AC-UI-01]
- **ui:** Resize, focus, swap and move panes from dividers and keys ([#157](https://github.com/Juandiazcar/ferrum/pull/157)) [FR-UI-004, FR-UI-014, AC-UI-01]
- **ui:** Drop a sidebar session on a pane ([#158](https://github.com/Juandiazcar/ferrum/pull/158)) [FR-UI-004, AC-UI-01]
- **app:** Keep and store the project layouts through the daemon ([#151](https://github.com/Juandiazcar/ferrum/pull/151)) [FR-PROJ-005, FR-UI-004, FR-SESS-008, AC-UI-01]
- **vt:** Select words by the word characters and cap a copy ([#159](https://github.com/Juandiazcar/ferrum/pull/159)) [FR-TERM-014]
- **proto:** Add the selection and clipboard messages (protocol 1.4) ([#160](https://github.com/Juandiazcar/ferrum/pull/160)) [FR-TERM-014, FR-UI-009, FR-TERM-009]
- **daemon:** Hold the selection and pass OSC 52 to the clients ([#161](https://github.com/Juandiazcar/ferrum/pull/161)) [FR-TERM-014, FR-UI-009, FR-TERM-009, AC-SEC-01]
- **platform:** Add the clipboard, clips, launching, X11 pointer ([#162](https://github.com/Juandiazcar/ferrum/pull/162)) [FR-UI-009, FR-UI-011, FR-TERM-016, AC-SEC-01]
- **config:** Add the auto-scroll pace and the right-click setting ([#163](https://github.com/Juandiazcar/ferrum/pull/163)) [FR-TERM-014, FR-UI-009]
- **ui:** Add the paste policy and the shell quoting of paths ([#164](https://github.com/Juandiazcar/ferrum/pull/164)) [FR-TERM-006, FR-UI-009, FR-UI-010, AC-UI-02, AC-SEC-01]
- **ui:** Find the link under the pointer in the terminal view ([#165](https://github.com/Juandiazcar/ferrum/pull/165)) [FR-TERM-016]
- **ui:** Select with the mouse and paint the selection ([#166](https://github.com/Juandiazcar/ferrum/pull/166)) [FR-TERM-014]
- **ui:** Copy, paste, drop and open links in the window ([#167](https://github.com/Juandiazcar/ferrum/pull/167)) [FR-TERM-014, FR-TERM-016, FR-UI-009, FR-UI-010, AC-SEC-01]
- **app:** Wire the selection, clipboard, drops and links ([#168](https://github.com/Juandiazcar/ferrum/pull/168)) [FR-UI-009, FR-UI-010, FR-UI-011, FR-TERM-016, AC-UI-02, AC-SEC-01]
- **daemon:** Find by stable lines, list prompts and track the cwd ([#181](https://github.com/Juandiazcar/ferrum/pull/181)) [FR-SESS-008, FR-TERM-009, FR-TERM-015]
- **ui:** Find in the scrollback and jump between prompts ([#182](https://github.com/Juandiazcar/ferrum/pull/182)) [AC-PERF-06, FR-SESS-008, FR-TERM-009, FR-TERM-015, FR-UI-014]
- **daemon:** Export and import the projects with their history ([#184](https://github.com/Juandiazcar/ferrum/pull/184)) [AC-DATA-01, FR-DATA-002, FR-DATA-003]
- **app:** Export and import projects from the window ([#185](https://github.com/Juandiazcar/ferrum/pull/185)) [AC-DATA-01, FR-DATA-002, FR-DATA-003]
- Hold synchronized updates and report all keys to kitty programs ([#186](https://github.com/Juandiazcar/ferrum/pull/186)) [FR-TERM-007, FR-TERM-008, NFR-PERF-02]
- **vt:** Decode images in bounded steps and show sixel images ([#187](https://github.com/Juandiazcar/ferrum/pull/187)) [FR-SESS-009, FR-TERM-001, FR-TERM-010, FR-TERM-012, FR-TERM-013, NFR-MEM-01, NFR-SEC-01]
- **vt:** Show the images of kitty and iTerm2 ([#188](https://github.com/Juandiazcar/ferrum/pull/188)) [FR-SESS-009, FR-TERM-009, FR-TERM-012, FR-TERM-013, NFR-PORT-01, NFR-REL-01, NFR-SEC-01]
- Keep, send and draw the images of the sessions ([#189](https://github.com/Juandiazcar/ferrum/pull/189)) [FR-SESS-009, FR-TERM-001, FR-TERM-007, FR-TERM-008, FR-TERM-009, FR-TERM-012, FR-TERM-013, NFR-PERF-01, NFR-PERF-04, NFR-SEC-01]
- **config:** Import themes and keep the user's own ([#190](https://github.com/Juandiazcar/ferrum/pull/190)) [FR-DATA-001, FR-TERM-002, FR-UI-007, FR-UI-008, FR-UI-014]
- **ui:** Show the settings, the shortcuts and the command palette ([#191](https://github.com/Juandiazcar/ferrum/pull/191)) [FR-PROJ-002, FR-SESS-004, FR-TERM-019, FR-UI-001, FR-UI-006, FR-UI-007, FR-UI-008, FR-UI-014]
- **app:** Apply and store the settings while running ([#192](https://github.com/Juandiazcar/ferrum/pull/192)) [FR-DATA-001, FR-SESS-004, FR-UI-006, FR-UI-007, FR-UI-008, FR-UI-014]
- Edit recipes, import themes and ring the bell from the settings ([#193](https://github.com/Juandiazcar/ferrum/pull/193)) [FR-DATA-003, FR-PROJ-003, FR-PROJ-007, FR-SESS-001, FR-SESS-004, FR-TERM-018, FR-TERM-019, FR-UI-002, FR-UI-006, FR-UI-007, FR-UI-008, FR-UI-014, FR-UI-015, FR-UI-018, NFR-MEM-01, NFR-PERF-01, NFR-PERF-03]
- Complete the code of v1.0 ([#194](https://github.com/Juandiazcar/ferrum/pull/194)) [AC-DATA-01, AC-MEM-01, AC-MEM-02, AC-MEM-03, AC-MEM-05, AC-PERF-01, AC-PERF-04, AC-PERF-05, AC-PERF-06, AC-TERM-03, FR-DATA-001, FR-DATA-002, FR-DATA-003, FR-DATA-004, FR-DATA-005, FR-DIST-001, FR-DIST-002, FR-DIST-003, FR-DIST-004, FR-PROJ-001, FR-PROJ-002, FR-PROJ-003, FR-PROJ-004, FR-PROJ-005, FR-PROJ-006, FR-PROJ-007, FR-SESS-001, FR-SESS-002, FR-SESS-003, FR-SESS-004, FR-SESS-006, FR-SESS-007, FR-SESS-008, FR-SESS-009, FR-TERM-001, FR-TERM-008, FR-TERM-009, FR-TERM-010, FR-TERM-011, FR-TERM-012, FR-TERM-013, FR-TERM-015, FR-TERM-017, FR-TERM-019, FR-UI-004, FR-UI-005, FR-UI-006, FR-UI-007, FR-UI-008, FR-UI-009, FR-UI-012, FR-UI-013, FR-UI-014, FR-UI-015, FR-UI-016, FR-UI-018, NFR-DOC-01, NFR-MEM-01, NFR-MEM-02, NFR-MEM-03, NFR-MEM-04, NFR-PERF-01, NFR-PERF-02, NFR-PERF-03, NFR-PERF-04, NFR-PERF-05, NFR-PERF-06, NFR-PORT-01, NFR-QUAL-01, NFR-REL-01, NFR-REL-02, NFR-SEC-01, NFR-SIZE-01]
- **ui:** Give panes and sessions a menu button ([#203](https://github.com/Juandiazcar/ferrum/pull/203)) [FR-UI-002, FR-UI-004, FR-UI-006, FR-UI-014, NFR-PERF-04, NFR-REL-01]


### Changed
- **ui:** Move the command table to its own file ([#154](https://github.com/Juandiazcar/ferrum/pull/154)) [FR-UI-014]


### Fixed
- **vt:** Clear the spacer when the head of a wide character goes ([#51](https://github.com/Juandiazcar/ferrum/pull/51)) [FR-TERM-003, NFR-REL-01]
- **vt:** Reconcile the resize repaint with the history ([#146](https://github.com/Juandiazcar/ferrum/pull/146)) [FR-TERM-010]
- **platform:** Never mark a surface the compositor reads purgeable ([#170](https://github.com/Juandiazcar/ferrum/pull/170)) [FR-TERM-007, AC-PERF-06, AC-MEM-01]
- **daemon:** Announce a project event after earlier session events ([#174](https://github.com/Juandiazcar/ferrum/pull/174)) [FR-SESS-002, FR-PROJ-001]
- **app:** Read the daemon's nonce after connecting to it ([#175](https://github.com/Juandiazcar/ferrum/pull/175)) [FR-SESS-008, NFR-REL-02, AC-SESS-02]
- **platform:** Wait until the deadline on Windows ([#179](https://github.com/Juandiazcar/ferrum/pull/179)) [NFR-PERF-06]
- Stop the X11 frame leak and the nightly Miri failures ([#177](https://github.com/Juandiazcar/ferrum/pull/177)) [AC-MEM-05, FR-UI-004]
- **pty:** Keep the user's hooks, prompt and status intact ([#183](https://github.com/Juandiazcar/ferrum/pull/183)) [FR-SESS-005, FR-SESS-008, FR-TERM-009, FR-TERM-015, FR-UI-014]
- **xtask:** Raise the version of the fuzz crates with a release ([#196](https://github.com/Juandiazcar/ferrum/pull/196)) [FR-DIST-004, NFR-SEC-01]
- Correct what the first manual run on macOS found ([#198](https://github.com/Juandiazcar/ferrum/pull/198)) [AC-UI-01, FR-PROJ-003, FR-SESS-008, FR-TERM-001, FR-UI-003, FR-UI-004, FR-UI-011]
- Name and quote a running session by what it runs ([#200](https://github.com/Juandiazcar/ferrum/pull/200)) [FR-SESS-004, FR-SESS-006, FR-TERM-020, FR-UI-010, FR-UI-011]
- Never lose a change to a project over its limits ([#201](https://github.com/Juandiazcar/ferrum/pull/201)) [FR-PROJ-001, FR-PROJ-002, FR-PROJ-007, FR-SESS-008, FR-UI-003, FR-UI-010]
- Lose no session in a move, and give ConPTY its stack ([#202](https://github.com/Juandiazcar/ferrum/pull/202)) [FR-PROJ-003, FR-SESS-005, FR-UI-003, NFR-REL-01, NFR-SIZE-01]


### Performance
- Speed up parsing with the push and the scrollback style table ([#52](https://github.com/Juandiazcar/ferrum/pull/52)) [NFR-PERF-02]
- **render:** Blend glyph rectangles and look up ASCII directly ([#109](https://github.com/Juandiazcar/ferrum/pull/109)) [NFR-PERF-03]
- **app:** Present through the platform's window presenter ([#144](https://github.com/Juandiazcar/ferrum/pull/144)) [AC-MEM-01, NFR-MEM-01, AC-PERF-06]
- Shorten the slow frames of a scroll ([#207](https://github.com/Juandiazcar/ferrum/pull/207)) [NFR-PERF-03, NFR-MEM-01, FR-TERM-011, NFR-REL-01]


### Security
- **deps:** Bump serde and serde_json past RUSTSEC-2026-0649/0650/0659 ([#117](https://github.com/Juandiazcar/ferrum/pull/117))
- **deps:** Bump serde in the config and proto fuzz lockfiles ([#129](https://github.com/Juandiazcar/ferrum/pull/129))

