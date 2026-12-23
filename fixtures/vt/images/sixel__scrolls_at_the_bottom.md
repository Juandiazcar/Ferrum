# sixel / scrolls_at_the_bottom

An image that reaches the bottom margin scrolls the screen, and the history keeps its rows.

Reference: VT340 manual, chapter 14 (https://vt100.net/docs/vt3xx-gp/chapter14.html). Terminal size: 20x6.

| hex | bytes | meaning |
|---|---|---|
| 74 6f 70 1b 5b 36 3b 31 48 | t o p ESC [ 6 ; 1 H | text, cursor on the last row |
| 1b 50 37 71 21 31 30 7e 2d 21 31 30 7e 2d 21 31 30 7e 2d 21 31 30 7e 1b 5c | ESC P 7 q ! 1 0 ~ - ! 1 0 ~ - ! 1 0 ~ - ! 1 0 ~ ESC \ | 10 x 24 pixels: two rows |
| 0d 0a 65 6e 64 | CR LF e n d | text under it |
