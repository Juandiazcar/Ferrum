# kitty / basic

A 2 x 2 RGBA image is transmitted and shown; the cursor moves past its cell.

Reference: https://sw.kovidgoyal.net/kitty/graphics-protocol/. Terminal size: 20x6.

| hex | bytes | meaning |
|---|---|---|
| 61 62 | a b | text |
| 1b 5f 47 61 3d 54 2c 69 3d 31 2c 73 3d 32 2c 76 3d 32 3b 2f 77 41 41 2f 2f 38 41 41 50 2f 2f 41 41 44 2f 2f 77 41 41 2f 77 3d 3d 1b 5c | ESC _ G a = T , i = 1 , s = 2 , v = 2 ; / w A A / / 8 A A P / / A A D / / w A A / w = = ESC \ | transmit and show |
| 63 | c | text |
