# kitty / malformed

Files are refused, broken data is answered with its error, and the text goes on.

Reference: https://sw.kovidgoyal.net/kitty/graphics-protocol/. Terminal size: 20x6.

| hex | bytes | meaning |
|---|---|---|
| 1b 5f 47 61 3d 54 2c 69 3d 31 2c 74 3d 66 3b 4c 32 56 30 59 79 39 77 59 58 4e 7a 64 32 51 3d 1b 5c | ESC _ G a = T , i = 1 , t = f ; L 2 V 0 Y y 9 w Y X N z d 2 Q = ESC \ | a file: refused |
| 61 | a | text |
| 1b 5f 47 61 3d 54 2c 69 3d 32 2c 66 3d 31 30 30 3b 41 41 41 41 1b 5c | ESC _ G a = T , i = 2 , f = 1 0 0 ; A A A A ESC \ | not a PNG |
| 62 | b | text |
| 1b 5f 47 61 3d 54 2c 69 3d 33 2c 73 3d 39 39 39 39 39 39 39 39 39 39 3b 41 41 41 41 1b 5c | ESC _ G a = T , i = 3 , s = 9 9 9 9 9 9 9 9 9 9 ; A A A A ESC \ | a number out of range: ignored |
| 63 | c | text |
| 1b 5f 47 61 3d 54 2c 69 3d 34 2c 73 3d 31 2c 76 3d 31 3b 41 41 41 41 41 41 3d 3d 18 | ESC _ G a = T , i = 4 , s = 1 , v = 1 ; A A A A A A = = CAN | cancelled by CAN |
| 64 | d | text |
