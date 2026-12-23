# kitty / chunks_and_placements

An image in two chunks, shown twice: scaled to 4 x 2 cells, and under the text.

Reference: https://sw.kovidgoyal.net/kitty/graphics-protocol/. Terminal size: 20x6.

| hex | bytes | meaning |
|---|---|---|
| 1b 5f 47 69 3d 37 2c 73 3d 32 2c 76 3d 32 2c 6d 3d 31 3b 2f 77 41 41 2f 2f 38 41 41 50 2f 2f 1b 5c | ESC _ G i = 7 , s = 2 , v = 2 , m = 1 ; / w A A / / 8 A A P / / ESC \ | first chunk |
| 1b 5f 47 6d 3d 30 3b 41 41 44 2f 2f 77 41 41 2f 77 3d 3d 1b 5c | ESC _ G m = 0 ; A A D / / w A A / w = = ESC \ | last chunk |
| 1b 5f 47 61 3d 70 2c 69 3d 37 2c 70 3d 31 2c 63 3d 34 2c 72 3d 32 2c 43 3d 31 1b 5c | ESC _ G a = p , i = 7 , p = 1 , c = 4 , r = 2 , C = 1 ESC \ | show in 4 x 2 cells |
| 1b 5b 34 3b 35 48 1b 5f 47 61 3d 70 2c 69 3d 37 2c 70 3d 32 2c 7a 3d 2d 31 1b 5c | ESC [ 4 ; 5 H ESC _ G a = p , i = 7 , p = 2 , z = - 1 ESC \ | show under the text |
| 1b 5f 47 61 3d 64 2c 64 3d 69 2c 69 3d 37 2c 70 3d 31 1b 5c | ESC _ G a = d , d = i , i = 7 , p = 1 ESC \ | delete the first placement |
