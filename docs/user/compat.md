# Compatibility

Programs see Ferrum as `xterm-256color` with 24-bit color. They can recognize it by `TERM_PROGRAM=Ferrum`
or `FERRUM=1`. On Windows `TERM` is not set, as programs there do not use it.

## The `xterm-ferrum` entry

An optional terminfo entry with only what Ferrum does. Beyond the usual, it tells programs about
24-bit color, colored and curly underlines, strikethrough, synchronized output, bracketed paste, focus reports, the
cursor's shape and color, and writing the clipboard (OSC 52). It leaves out what xterm has and Ferrum does
not: blinking text, left and right margins, the title stack, printing, memory lock and the meta mode.
Tests compare it with the terminal's answers, its modes and its keys.

`TERM` stays `xterm-256color` unless you change it. To use the entry, from the repository:

```bash
tic -x assets/terminfo/xterm-ferrum.terminfo
```

Then put `TERM=xterm-ferrum` in the *Environment* of a [shell profile](settings.md#shells--profiles). Do the same on every
computer you reach with `ssh`: without the entry, programs there do not know the terminal. The packages for Linux
are made to install it.

## Differences between systems

| | Linux | macOS | Windows |
|---|---|---|---|
| Copy and paste besides the shortcuts | a selection is pasted with the middle button | none | right-click copies or pastes; `Ctrl+V` pastes outside full-screen programs |
| Files dropped on the window | X11 only, not on Wayland | yes | yes |
| Titlebar | Ferrum's; the system's with tiling window managers on X11 | Ferrum's, with the system's buttons | Ferrum's; no snap menu over the maximize button |
| Menu bar, *Secure Keyboard Entry* | none | yes | none |
| Shortcut of *Pass keys through* | `Ctrl+Shift+Esc` | the default is the system's *Force Quit*: choose another | the default is the system's Task Manager: choose another |
| Sound of the bell | X11 only, not on Wayland | yes | yes |
| A project shown in another window | X11: that window comes to the front; Wayland: the desktop marks it | comes to the front | comes to the front |
| Folder of a session without shell integration | read from the system | the last one known | the last one known |
| Clipboard reads by programs (OSC 52, *Ask to read*) | yes | yes | no: the Windows console layer does not pass them on |
| Size of images in pixels | told to programs | told to programs | a program has to ask for it |

This table comes from the code. What a person has not yet checked on each system, most of Linux and
Windows included, is in [manual-verification.md](../manual-verification.md).

## Differences from xterm

This part is for authors of terminal programs. Ferrum targets `xterm-256color` (FR-TERM-001). Every
deliberate difference, every sequence that is not implemented and every choice that follows the
reference tests of another terminal is listed here with the test that pins it (`docs/05` §9). Paths are relative to the repository root;
`fixtures/vt/<topic>/<name>__<variant>` is a fixture (`.in` bytes, `.md` annotation, `.snap`
snapshot).

### Deviations

| Behavior | xterm | Ferrum | Test |
|---|---|---|---|
| DECALN (`ESC # 8`) | fills with `E` and homes the cursor (as far as known) | fills with `E` in the default style; the cursor and the margins stay | `tests/alacritty_ref.rs` `decaln_reset`, `fixtures/vt/edit/decaln__basic` |
| EL / ED with a pending wrap | erases from the cursor cell | EL and ED do not cancel a pending wrap; EL 0 with a pending wrap does nothing | `alacritty_ref` `erase_in_line`, `fixtures/vt/erase/el__mode0` |
| ECH, ICH, DCH with a pending wrap | cancel it | keep it | `alacritty_ref` `erase_chars_reset`, `insert_blank_reset`, `delete_chars_reset` |
| RIS (`ESC c`) | resets the terminal | resets what Alacritty's `Term::reset_state` resets (Q-23, Q-25): also discards the scrollback and resets the cursor style; clears the title without sending an event; keeps the palette and the working directory | `alacritty_ref` `grid_reset`, `fixtures/vt/edit/ris__basic`, `fixtures/vt/edit/ris__cursor_style`, `tests/reset.rs` |
| DECSC memory of the alternate screen | one per screen | one per screen, kept while the screen is freed between visits; character sets are shared by both screens | `alacritty_ref` `saved_cursor_alt`, `fixtures/vt/altscreen/alt1049__cursor_saved_and_restored` |
| Alternate screen modes 47, 1047, 1049 | 47 keeps the contents between visits | all three start from a blank alternate screen, which is freed on exit | `fixtures/vt/altscreen/alt47__basic` |
| DECCOLM (`CSI ? 3 h/l`) | resizes the window | the terminal never resizes itself: it clears the screen, homes the cursor and resets the margins; the UI owns the size | `fixtures/vt/modes/deccolm__basic`, `alacritty_ref` `deccolm_reset` |
| Tab characters | cells stay blank | cells stay blank (Alacritty stores `\t`; the import reads it as a blank) | `alacritty_ref` `tab_rendering`, `vttest_tab_clear_set` |
| SGR 21 | double underline | cancels bold (the Alacritty reference test expects it; `4:2` is the double underline) | `alacritty_ref` `underline`, `fixtures/vt/sgr/cancel_bold__basic` |
| Hyperlink and underline-color ids | one table entry per distinct link | ids that no row uses (screen, alternate screen, history) are released when the table is full and reused; the history is not read back, a per-block summary of its ids is kept at push time; if all 4 095 are in use the new link shows as plain text and the refusal is counted; after a sweep, refusals are not swept again for a number proportional to the work the sweep did (`WORK_PER_REFUSAL`) | `tests/extras.rs`, `tests/alloc_extras.rs` |
| DCS answers | at the string terminator | DECRQSS and XTGETTCAP are answered only when the string ends with a terminator (ST, or an ESC that starts the next sequence, however the bytes are cut); CAN, SUB and the watchdog cancel it unanswered | `tests/strings.rs`, `tests/chunking.rs` |
| Terminal size | any | clamped to 1..=1 024 columns and 1..=512 rows (8 MiB of cells per grid); `Terminal::resize` returns the size applied and `Size::exact` refuses a size outside the range (ADR 0028) | `src/size.rs` tests |
| OSC 8 without an `id` | each link is distinct | the same URI is one link | `fixtures/vt/osc/osc8__id_and_semicolons` |
| Color names in OSC 4, 10, 11, 12 | X11 names accepted | only `rgb:` and `#` forms | `fixtures/vt/osc/osc4__malformed_specs`, `osc10__malformed_spec` |
| Size of the window with its frame (`CSI 14 ; 2 t`) | the size with the frame | the size of the text, as `CSI 14 t` | `tests/ignored.rs` `the_size_of_the_window_is_that_of_its_text` |
| Width of a cluster | per implementation | `unicode-width` of the whole cluster (a spacing mark keeps its advance; an emoji modifier after a non-emoji joins its base) | `tests/unicode_vectors.rs`, `fixtures/vt/unicode/emoji_modifier__malformed_modifier_alone` |
| Over-limit input | varies | titles over 1 024 bytes, URIs over 4 096 bytes, clipboard over 1 MB, more than 32 parameters, clusters over 64 bytes, an OSC 4 asking for more than 256 colors and a hyperlink table whose ids are all in use are dropped or cut. An OSC over 1 MiB, and a DCS, APC, PM, SOS, CSI or escape sequence over 1 MiB, is cancelled at the first byte over the cap: its buffer is freed, a DCS is not answered, and the rest of it is discarded without being stored up to its terminator (its final byte, ST, BEL for an OSC, CAN or SUB; an ESC is kept and starts the next sequence), so nothing of the payload reaches the screen | `tests/watchdog.rs`, `tests/chunking.rs`, `tests/strings.rs`, `tests/osc.rs`, `tests/extras.rs`, `fixtures/vt/osc/title__malformed_too_long`, `fixtures/vt/sgr/params__malformed_too_many` |
| A history row over 16 KiB of text | not applicable | a full-width row of long clusters is kept in the history with its text cut to 16 KiB and without styles, and still counts as one line | `tests/print.rs` `a_row_of_long_clusters_still_counts_as_one_history_line`, `ferrum-scrollback/tests/roundtrip.rs` |
| Grapheme clusters | per implementation | a grid holds at most 4 096 distinct multi-scalar clusters; when full, the unused ones are released, at most once per `WORK_PER_REFUSAL` cells of work, and a mark that does not fit is dropped | `src/grid/clusters.rs` tests |
| 8-bit C1 controls | 8-bit mode switchable | the `vte` UTF-8 model: C1 scalars (U+0080 to U+009F) are executed as controls, raw 0x80 to 0x9F bytes are executed too; a raw C1 byte inside an unfinished CSI is ignored and the CSI completes, as in `vte` and Alacritty | `fixtures/vt/controls/ignored__malformed_c1_bytes`, `fixtures/vt/controls/c1_ind__malformed_inside_csi`, `fixtures/vt/controls/c1_ind__basic`, `c1_nel__basic`, `c1_hts__basic`, `c1_ri__basic` |
| Wide character in a one-column terminal | clipped | dropped | `fixtures/vt/print/wide__malformed_one_column` |
| Resize | reflow varies | width changes reflow the primary screen and the history, the cursor row stays on screen; the alternate screen is cut, not reflowed | `tests/reflow.rs` |
| Images: size | per implementation | at most 10 000 pixels a side and 64 megapixels, 256 images and 1 024 placements per session; the oldest go first. All the images of all sessions, those being sent and decoded included, share `performance.image_cache_mib` (3 MiB; half in the daemon, half in the window): a larger one is stored scaled down, and over it the images used longest ago go | `tests/images.rs` `the_number_of_images_is_bounded`, `tests/alloc_images.rs`; `ferrum-daemon` `server/tests/images.rs` |
| Images: data of one image | kitty: 400 MB | two thirds of the daemon's half, 1 MiB by default: of the file or pixels for the kitty protocol and iTerm2's `MultipartFile`, of the sequence for sixel. iTerm2's `File=` is one sequence of at most 1 MiB, so about 768 KiB of file; the parser holds no longer one. kitty graphics answers `EFBIG`; the others have no answer: the image is left out and the daemon's log says so at its `debug` level, without content | `tests/image_transfers.rs` `one_image_may_send_two_thirds_of_the_room_whatever_its_protocol` |
| Images: interlaced PNG | no limit | only when the whole image fits what is free, since its rows come out of order (900 x 900 gray fits, 600 x 600 RGBA does not); otherwise refused (`EFBIG`) | `tests/alloc_images.rs` |
| Images: one not sent to its end | waits | given up 5 s after its last part, and 60 s after its first one (`ETIMEDOUT` in the kitty protocol); also when the program begins another image, of any protocol | `ferrum-daemon` `server/tests/images.rs` `an_image_nobody_sends_to_its_end_is_given_up`, `an_image_that_comes_a_byte_at_a_time_is_given_up_too`; `tests/image_transfers.rs` `a_session_sends_one_image_at_a_time` |
| Images on top of each other | all blended | of a row of cells, as many images are blended as cover it four times, from the top down; an opaque one hides those below | `ferrum-ui` `terminal/images/tests.rs` `a_row_is_covered_a_bounded_number_of_times` |
| Images: announcement | always | DA1 says `4` (sixel), and the size of a cell is answered in real pixels, once a window showed how large its cells are; with `terminal.images = false` images are ignored and not announced | `tests/images.rs` `images_off_means_ignored_and_not_announced` |
| Sixel and iTerm2 images | varies | an image hangs on its cells: text and erases remove the part they touch, and the cursor goes to the image's first column on its last row (sixel) or after it (iTerm2) | `tests/images.rs` `text_and_erases_remove_the_part_of_an_image_they_touch` |
| Images and resize | varies | an image moves with its line; the part of a sixel or iTerm2 image past a narrower screen is cut and does not come back | `tests/images.rs` `a_reflow_moves_images_with_their_text_and_cuts_them_at_the_new_edge` |
| Images on Windows | no limit | ConPTY has no place for the size in pixels, so a program has to ask for it (`CSI 14 t`, `CSI 16 t`) | none: the API has no such field |
| Kitty keyboard: Caps Lock and Num Lock (bits 64 and 128) | the state of the lock | inferred from the keys typed since the window opened: the window system does not tell it; the Mac's keypad has no Num Lock | `ferrum-app` `src/keys/held.rs` tests |

### Not implemented

| Sequence or feature | Behavior | Why | Test |
|---|---|---|---|
| Protected erase: DECSCA (`CSI Ps " q`), DECSED (`CSI ? Ps J`), DECSEL (`CSI ? Ps K`) | ignored; protected erase is not supported | Alacritty has none and its reference test expects the text to stay (maintainer decision Q-25) | `tests/alacritty_ref.rs` `selective_erasure` |
| Title and icon reports (`CSI 21 t`, `CSI 20 t`), title stack (`CSI 22 t`, `23 t`) and its position (`CSI # S`) | ignored, no answer | injection risk (`docs/10` §3 item 1) | `tests/ignored.rs`, `fixtures/vt/reports/dsr_status__malformed_unknown_report` |
| Window reports: whether it is minimized (`CSI 11 t`), its position (`13`), the size of the screen in pixels (`15`) and in characters (`19 t`) | no answer | a program needs only the size of the text and of a cell, which are answered (`CSI 14`, `16` and `18 t`) | `tests/ignored.rs` |
| Window changes: `CSI 1 t` to `10 t`, `CSI Ps t` from 24 on, `CSI Ps $ \|`, `CSI Ps * \|` | ignored | the user owns the window and its size | `tests/ignored.rs` |
| Terminal parameters, DECREQTPARM (`CSI Ps x`), and the old way to ask for the device attributes (`ESC Z`) | no answer | replaced by `CSI c`, which is answered | `tests/ignored.rs` |
| Status of the printer, the keys, the locator, the macros, the data and the sessions (`CSI ? 15 n`, `25`, `26`, `53`, `55`, `56`, `62`, `63`, `75`, `85 n`), and light or dark (`CSI ? 996 n`) | no answer | not in FR-TERM; the background color is answered (OSC 11) | `tests/ignored.rs` |
| Reports of the screen and its state: checksum DECRQCRA (`CSI ... * y`) and its options (`CSI Ps # y`), DECRQPSR (`CSI Ps $ w`) and its way back DECRSPS (`DCS Ps $ t`), DECRQTSR (`CSI Ps $ u`), the part in view DECRQDE (`CSI " v`), colors and styles (`CSI # \|`, `CSI # R`) | no answer | what is on the screen is not told to programs (`docs/10` §3) | `tests/ignored.rs` |
| Reports of options: of the keys (`CSI ? Ps m`, `CSI > Ps g`), the margins (`CSI ? e`), the preferred character set (`CSI & u`), resources (`DCS + Q`) and what is allowed (`OSC 60`, `61`, `62`) | no answer | Ferrum has none of these options | `tests/ignored.rs` |
| The locator: `CSI Ps ' z`, `CSI Ps ' {`, `CSI ... ' w`, `CSI Ps ' \|` | ignored, no answer | the mouse is told with SGR (FR-TERM-005) | `tests/ignored.rs` |
| Conformance level and 8-bit answers: DECSCL (`CSI Ps ; Ps " p`), `ESC SP F`, `G`, `L`, `M`, `N` | ignored | answers are always 7-bit | `tests/ignored.rs` |
| Lines of double height or width (`ESC # 3`, `# 4`, `# 5`, `# 6`) | ignored: the line has its usual size | not in FR-TERM | `tests/ignored.rs` |
| Character sets besides ASCII, British and DEC graphics: other finals of `ESC (`, `ESC )`, `ESC *` and `ESC +`, 96-character sets (`ESC -`, `ESC .`, `ESC /`), the right half (`ESC \|`, `ESC }`, `ESC ~`), the preferred set (`DCS Ps ! u`), and leaving UTF-8 (`ESC % @`, `ESC % G`) | ignored | Ferrum is UTF-8 only | `tests/ignored.rs` |
| Columns: `ESC 6`, `ESC 9`, `CSI Ps SP @`, `CSI Ps SP A`, `CSI Ps ' }`, `CSI Ps ' ~`, and tab stops every 8 (`CSI ? 5 W`) | ignored | not in FR-TERM | `tests/ignored.rs` |
| `ESC F`, guarded areas (`ESC V`, `ESC W`), memory lock (`ESC l`, `ESC m`) | ignored | not in FR-TERM | `tests/ignored.rs` |
| Stacks of styles, colors and modes: `CSI # {`, `CSI # }`, `CSI # p`, `CSI # q`, `CSI # P`, `CSI # Q`, `CSI ? Ps s`, `CSI ? Ps r` | ignored | not in FR-TERM | `tests/ignored.rs` |
| Other options of xterm (`CSI > Ps e`, `CSI > Ps f`, `CSI > Ps n`, `CSI > Ps p`, `CSI > Ps s`, `CSI > Ps t`, `CSI > Ps T`, `CSI 7 SP q`), of the VT520 (`CSI Ps SP t`, `CSI Ps SP u`, `CSI Ps * x`, `CSI Ps $ }`, `CSI Ps $ ~`) and VT525 (`CSI ... , \|`, `CSI ... , }`), its lights (`CSI Ps q`), and scrolling down by its ECMA-48 name (`CSI Ps ^`) | ignored | not in FR-TERM; `CSI Ps T` scrolls down | `tests/ignored.rs` |
| Printing (`CSI Ps i`, `CSI ? Ps i`) and keys a program defines (`DCS Ps \|`, `DCS + p`) | ignored | not in FR-TERM; what a key sends is the user's | `tests/ignored.rs` |
| The other modes: ANSI `2` and `12`, and the private ones DECRQM (`CSI ? Ps $ p`) answers with 0 | ignored | not in FR-TERM | `tests/ignored.rs` |
| Fonts, frames and superscripts of SGR: `10` to `20`, `26`, `50` to `52`, `54`, `60` to `65`, `73` to `75` | ignored | not in FR-TERM | `tests/ignored.rs` |
| X properties (`OSC 3`), special colors (`5`, `6`), the colors of the pointer, the selection and Tektronix (`13` to `19`), the pointer's shape (`22`), the log (`46`), the font (`50`), and their resets (`105`, `106`, `113` to `119`) | ignored, no answer | the colors that are answered are those of OSC 4, 10, 11 and 12 | `tests/ignored.rs` |
| Other names for the title and the icon: `OSC 21`, `OSC I`, `OSC l`, `OSC L` | ignored | OSC 0, 1 and 2 set them | `tests/ignored.rs` |
| ENQ answerback | ignored | no user data in replies (`docs/10` §3 item 3) | `fixtures/vt/controls/ignored__basic` |
| XTGETTCAP | every query answered "not available" (`DCS 0 + r ST`) | no capability database | `fixtures/vt/dcs/xtgettcap__basic` |
| DECRQSS other than `m`, `r`, `SP q` | answered "invalid" | safe subset (`docs/10` §3 item 3) | `fixtures/vt/dcs/decrqss__malformed_unknown_and_long` |
| Mouse encodings 1005 and 1015, mouse modes 1001 and 1016 | ignored | only X10/normal/button/any with SGR (FR-TERM-005) | `fixtures/vt/modes/mouse_unsupported__basic`, `mouse_unsupported__malformed_after_sgr_encoding` |
| The start of highlight tracking: `CSI Ps ; Ps ; Ps ; Ps ; Ps T` | ignored: it does not scroll | mode 1001 is not implemented | `tests/ignored.rs` |
| Left and right margins (DECSLRM, mode 69) | ignored | not in FR-TERM | `fixtures/vt/modes/margins_unsupported__basic` (CSI s stays save cursor: `fixtures/vt/cursor/scosc_scorc__basic`) |
| Rectangles: copy (`CSI ... $ v`), fill (`CSI ... $ x`), erase (`CSI ... $ z`, `CSI ... $ {`), change styles (`CSI ... $ r`, `CSI ... $ t`) | ignored | not in FR-TERM | `tests/ignored.rs`, `fixtures/vt/modes/margins_unsupported__malformed_deccra_ignored` |
| `modifyOtherKeys` (`CSI > 4 ; n m`), DA3, DECLL | ignored | the UI encodes keys; kitty keyboard protocol is tracked | `fixtures/vt/reports/modify_other_keys__basic`, `fixtures/vt/reports/da3__basic`, `fixtures/vt/modes/decll__basic` |
| Kitty graphics: transmission from a file, a temporary file or shared memory (`t=f`, `t`, `s`) | refused with `EBADF`; only data in the sequence (`t=d`) | a program must not make Ferrum read files (`docs/10` §3) | `tests/kitty_graphics.rs` `what_is_not_supported_or_wrong_is_answered_with_its_code` |
| Kitty graphics: animation (`a=f`, `a`, `c`), Unicode placeholders (`U=1`), relative placements (`P`, `Q`) | refused with `EINVAL` | outside the subset of FR-TERM-012 | the same test |
| iTerm2 images in another format than PNG, files to download (`inline=0`) | ignored | the subset of FR-TERM-009: one decoder, no file is written | `fixtures/vt/osc/osc1337_file__malformed` |
| ReGIS (`DCS Ps p`), Tektronix mode (`CSI ? 38 h`), VT52 mode (`CSI ? 2 l`); so none of their own sequences either | ignored | not in FR-TERM | `tests/ignored.rs` |
| Other DCS, APC, PM and SOS strings | ignored | not in FR-TERM | `fixtures/vt/dcs/unknown__ignored`, `apc_pm_sos__ignored` |
| OSC 9 notifications and other OSC 9 forms | ignored (only `9;4` progress) | out of scope | `fixtures/vt/osc/osc9_4__malformed` |
| Color names, special colors in OSC 4 | ignored | out of scope | `fixtures/vt/osc/osc4__malformed_specs` |
