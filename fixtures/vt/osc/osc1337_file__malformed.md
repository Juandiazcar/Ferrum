# osc1337_file / malformed

Downloads, other formats and broken data show nothing, and are never written anywhere.

Reference: https://iterm2.com/documentation-images.html. Terminal size: 20x6.

| hex | bytes | meaning |
|---|---|---|
| 1b 5d 31 33 33 37 3b 46 69 6c 65 3d 6e 61 6d 65 3d 59 51 3d 3d 3a 69 56 42 4f 52 77 30 4b 47 67 6f 41 41 41 41 4e 53 55 68 45 55 67 41 41 41 41 51 41 41 41 41 43 43 41 49 41 41 41 44 77 79 75 6f 30 41 41 41 41 44 30 6c 45 51 56 52 34 6e 47 4e 67 61 50 69 50 51 4d 67 63 41 4a 4f 36 43 2f 6b 52 31 72 67 6f 41 41 41 41 41 45 6c 46 54 6b 53 75 51 6d 43 43 07 | ESC ] 1 3 3 7 ; F i l e = n a m e = Y Q = = : i V B O R w 0 K G g o A A A A N S U h E U g A A A A Q A A A A C C A I A A A D w y u o 0 A A A A D 0 l E Q V R 4 n G N g a P i P Q M g c A J O 6 C / k R 1 r g o A A A A A E l F T k S u Q m C C BEL | a download: ignored |
| 61 | a | text |
| 1b 5d 31 33 33 37 3b 46 69 6c 65 3d 69 6e 6c 69 6e 65 3d 31 3a 52 30 6c 47 4f 44 6c 68 41 51 41 42 41 41 41 41 41 43 77 3d 07 | ESC ] 1 3 3 7 ; F i l e = i n l i n e = 1 : R 0 l G O D l h A Q A B A A A A A C w = BEL | a GIF: not shown |
| 62 | b | text |
| 1b 5d 31 33 33 37 3b 46 69 6c 65 3d 69 6e 6c 69 6e 65 3d 31 3a 21 21 07 | ESC ] 1 3 3 7 ; F i l e = i n l i n e = 1 : ! ! BEL | not base64 |
| 63 | c | text |
| 1b 5d 31 33 33 37 3b 46 69 6c 65 3d 69 6e 6c 69 6e 65 3d 31 07 | ESC ] 1 3 3 7 ; F i l e = i n l i n e = 1 BEL | no data |
| 64 | d | text |
| 1b 5d 31 33 33 37 3b 53 65 74 4d 61 72 6b 07 | ESC ] 1 3 3 7 ; S e t M a r k BEL | another command: ignored |
