# sixel / malformed

Data that breaks off or asks for too much shows nothing, and the text goes on.

Reference: VT340 manual, chapter 14 (https://vt100.net/docs/vt3xx-gp/chapter14.html). Terminal size: 20x6.

| hex | bytes | meaning |
|---|---|---|
| 1b 50 71 1b 5c | ESC P q ESC \ | no data |
| 61 | a | text |
| 1b 50 71 21 39 39 39 39 39 7e 1b 5c | ESC P q ! 9 9 9 9 9 ~ ESC \ | wider than any image |
| 62 | b | text |
| 1b 50 71 7e 7e 18 | ESC P q ~ ~ CAN | cancelled by CAN |
| 63 | c | text |
