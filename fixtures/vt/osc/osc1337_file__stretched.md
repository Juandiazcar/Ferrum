# osc1337_file / stretched

Both sides given: the image fits in them, or fills them without its shape.

Reference: https://iterm2.com/documentation-images.html. Terminal size: 20x6.

| hex | bytes | meaning |
|---|---|---|
| 1b 5d 31 33 33 37 3b 46 69 6c 65 3d 69 6e 6c 69 6e 65 3d 31 3b 77 69 64 74 68 3d 35 30 25 3b 68 65 69 67 68 74 3d 31 3a 69 56 42 4f 52 77 30 4b 47 67 6f 41 41 41 41 4e 53 55 68 45 55 67 41 41 41 41 51 41 41 41 41 43 43 41 49 41 41 41 44 77 79 75 6f 30 41 41 41 41 44 30 6c 45 51 56 52 34 6e 47 4e 67 61 50 69 50 51 4d 67 63 41 4a 4f 36 43 2f 6b 52 31 72 67 6f 41 41 41 41 41 45 6c 46 54 6b 53 75 51 6d 43 43 1b 5c | ESC ] 1 3 3 7 ; F i l e = i n l i n e = 1 ; w i d t h = 5 0 % ; h e i g h t = 1 : i V B O R w 0 K G g o A A A A N S U h E U g A A A A Q A A A A C C A I A A A D w y u o 0 A A A A D 0 l E Q V R 4 n G N g a P i P Q M g c A J O 6 C / k R 1 r g o A A A A A E l F T k S u Q m C C ESC \ | fits 10 cells by 1: 40 x 20 pixels |
| 0d 0a | CR LF | next line |
| 1b 5d 31 33 33 37 3b 46 69 6c 65 3d 69 6e 6c 69 6e 65 3d 31 3b 77 69 64 74 68 3d 33 30 70 78 3b 68 65 69 67 68 74 3d 32 3b 70 72 65 73 65 72 76 65 41 73 70 65 63 74 52 61 74 69 6f 3d 30 3a 69 56 42 4f 52 77 30 4b 47 67 6f 41 41 41 41 4e 53 55 68 45 55 67 41 41 41 41 51 41 41 41 41 43 43 41 49 41 41 41 44 77 79 75 6f 30 41 41 41 41 44 30 6c 45 51 56 52 34 6e 47 4e 67 61 50 69 50 51 4d 67 63 41 4a 4f 36 43 2f 6b 52 31 72 67 6f 41 41 41 41 41 45 6c 46 54 6b 53 75 51 6d 43 43 1b 5c | ESC ] 1 3 3 7 ; F i l e = i n l i n e = 1 ; w i d t h = 3 0 p x ; h e i g h t = 2 ; p r e s e r v e A s p e c t R a t i o = 0 : i V B O R w 0 K G g o A A A A N S U h E U g A A A A Q A A A A C C A I A A A D w y u o 0 A A A A D 0 l E Q V R 4 n G N g a P i P Q M g c A J O 6 C / k R 1 r g o A A A A A E l F T k S u Q m C C ESC \ | 30 x 40 pixels |
