# sixel_display / malformed_reset

DECSDM reset twice: sixel scrolling, the default.

Reference: xterm ctlseqs, mode 80. Terminal size: 20x6.

| hex | bytes | meaning |
|---|---|---|
| 1b 5b 3f 38 30 6c 1b 5b 3f 38 30 6c | ESC [ ? 8 0 l ESC [ ? 8 0 l | DECSDM reset |
| 1b 5b 33 3b 33 48 | ESC [ 3 ; 3 H | cursor |
| 1b 50 39 71 21 31 30 7e 1b 5c | ESC P 9 q ! 1 0 ~ ESC \ | 10 x 6 pixels at the cursor |
