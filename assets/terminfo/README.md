# assets/terminfo

`xterm-ferrum.terminfo` is the source of the optional `xterm-ferrum` entry (`FR-TERM-001`):
`xterm-256color` plus what Ferrum adds (true color, colored and curly underlines, synchronized
output, strikethrough, bracketed paste and focus reports), without what it does not do (printing,
memory lock). `TERM=xterm-256color` stays the default.

To use it, install it with `tic -x xterm-ferrum.terminfo` (also on the hosts you `ssh` to) and set
`TERM=xterm-ferrum` in the environment of a shell profile. The packages of Linux
install it (`cargo xtask dist`).
