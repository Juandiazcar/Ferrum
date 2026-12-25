# osc1337_file / parts

The same image as `inline`, sent in parts as today's `imgcat` does.

Reference: https://iterm2.com/documentation-images.html. Terminal size: 20x6.

| hex | bytes | meaning |
|---|---|---|
| 1b 5d 31 33 33 37 3b 46 69 6c 65 50 61 72 74 3d 41 41 41 41 07 | ESC ] 1 3 3 7 ; F i l e P a r t = A A A A BEL | a part of no image: ignored |
| 61 | a | text |
| 1b 5d 31 33 33 37 3b 4d 75 6c 74 69 70 61 72 74 46 69 6c 65 3d 6e 61 6d 65 3d 59 51 3d 3d 3b 73 69 7a 65 3d 37 32 3b 69 6e 6c 69 6e 65 3d 31 3b 77 69 64 74 68 3d 34 07 | ESC ] 1 3 3 7 ; M u l t i p a r t F i l e = n a m e = Y Q = = ; s i z e = 7 2 ; i n l i n e = 1 ; w i d t h = 4 BEL | an image comes, 4 cells wide |
| 1b 5d 31 33 33 37 3b 46 69 6c 65 50 61 72 74 3d 69 56 42 4f 52 77 30 4b 47 67 6f 41 41 41 41 4e 53 55 68 45 55 67 41 41 41 41 51 41 41 41 41 43 43 41 49 41 41 41 44 77 79 75 6f 30 41 41 41 41 07 | ESC ] 1 3 3 7 ; F i l e P a r t = i V B O R w 0 K G g o A A A A N S U h E U g A A A A Q A A A A C C A I A A A D w y u o 0 A A A A BEL | its first part |
| 62 | b | text between the parts |
| 1b 5d 31 33 33 37 3b 46 69 6c 65 50 61 72 74 3d 44 30 6c 45 51 56 52 34 6e 47 4e 67 61 50 69 50 51 4d 67 63 41 4a 4f 36 43 2f 6b 52 31 72 67 6f 41 41 41 41 41 45 6c 46 54 6b 53 75 51 6d 43 43 07 | ESC ] 1 3 3 7 ; F i l e P a r t = D 0 l E Q V R 4 n G N g a P i P Q M g c A J O 6 C / k R 1 r g o A A A A A E l F T k S u Q m C C BEL | its last part |
| 1b 5d 31 33 33 37 3b 46 69 6c 65 45 6e 64 07 | ESC ] 1 3 3 7 ; F i l e E n d BEL | shown at the cursor |
| 63 | c | text |
| 1b 5d 31 33 33 37 3b 46 69 6c 65 45 6e 64 07 | ESC ] 1 3 3 7 ; F i l e E n d BEL | nothing left to end: ignored |
