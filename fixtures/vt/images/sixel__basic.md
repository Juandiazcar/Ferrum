# sixel / basic

Two bands of 20 x 12 pixels in red: 2 x 1 cells of 10 x 20 pixels, the size until a client says another. The cursor stays on the row of the last band.

Reference: VT340 manual, chapter 14 (https://vt100.net/docs/vt3xx-gp/chapter14.html). Terminal size: 20x6.

| hex | bytes | meaning |
|---|---|---|
| 61 62 | a b | text |
| 1b 50 37 3b 30 3b 30 71 | ESC P 7 ; 0 ; 0 q | sixel, square pixels |
| 23 31 3b 32 3b 31 30 30 3b 30 3b 30 | # 1 ; 2 ; 1 0 0 ; 0 ; 0 | color 1 is red |
| 23 31 21 32 30 7e 2d | # 1 ! 2 0 ~ - | 20 columns, next band |
| 21 32 30 7e | ! 2 0 ~ | 20 columns |
| 1b 5c | ESC \ | ST |
| 63 | c | text over the first cell |
