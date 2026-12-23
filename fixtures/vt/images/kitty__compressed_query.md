# kitty / compressed_query

A query with zlib data is answered and stores nothing.

Reference: https://sw.kovidgoyal.net/kitty/graphics-protocol/. Terminal size: 20x6.

| hex | bytes | meaning |
|---|---|---|
| 1b 5f 47 61 3d 71 2c 69 3d 33 31 2c 73 3d 32 2c 76 3d 32 2c 6f 3d 7a 3b 65 4a 78 6a 59 45 41 46 41 41 41 51 41 41 45 3d 1b 5c | ESC _ G a = q , i = 3 1 , s = 2 , v = 2 , o = z ; e J x j Y E A F A A A Q A A E = ESC \ | query |
| 1b 5f 47 61 3d 70 2c 69 3d 33 31 1b 5c | ESC _ G a = p , i = 3 1 ESC \ | nothing to show |
