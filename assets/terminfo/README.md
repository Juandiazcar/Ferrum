# assets/terminfo

`xterm-ferrum.terminfo` is the source of the optional `xterm-ferrum` entry (`FR-TERM-001`):
what `xterm-256color` says as far as Ferrum does it, plus true color, colored and curly underlines,
synchronized output, strikethrough, bracketed paste and focus reports. It is whole, without `use=`: the
entry of xterm differs from system to system, and has what Ferrum does not do (blinking text, margins
at the sides, the title stack, printing, memory lock). Tests of `ferrum-vt` (`tests/terminfo.rs`) and
`ferrum-ui` (`input/terminfo_tests.rs`) compare it with the terminal's answers and the keys. `TERM=xterm-256color` stays the default.

To use it, install it with `tic -x xterm-ferrum.terminfo` (also on the hosts you `ssh` to) and set
`TERM=xterm-ferrum` in the environment of a shell profile. The packages of Linux
install it (`cargo xtask dist`).
