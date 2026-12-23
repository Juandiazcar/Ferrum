# sixel_display / basic

With DECSDM set the image starts at the top left corner and is cut at the bottom of the screen; the cursor stays.

Reference: DEC STD 070, DECSDM; xterm ctlseqs, mode 80 (the VT340 manual has the two states swapped). Terminal size: 20x6.

| hex | bytes | meaning |
|---|---|---|
| 1b 5b 3f 38 30 68 | ESC [ ? 8 0 h | DECSDM set |
| 1b 5b 33 3b 33 48 | ESC [ 3 ; 3 H | cursor |
| 1b 50 39 71 21 31 30 7e 1b 5c | ESC P 9 q ! 1 0 ~ ESC \ | 10 x 6 pixels |
| 78 | x | text at the cursor |
