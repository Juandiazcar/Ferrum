# window_size / pixels

CSI 14 t reports the text area in pixels, and CSI 16 t a cell.

Reference: xterm ctlseqs: window ops. Terminal size: 20x6.

| hex | bytes | meaning |
|---|---|---|
| 1b 5b 31 34 74 | ESC [ 1 4 t | text area in pixels |
| 1b 5b 31 36 74 | ESC [ 1 6 t | cell in pixels |
