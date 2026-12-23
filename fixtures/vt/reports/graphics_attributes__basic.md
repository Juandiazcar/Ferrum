# graphics_attributes / basic

XTSMGRAPHICS reports 256 color registers and the size of the screen in pixels.

Reference: xterm ctlseqs: CSI ? Pi ; Pa ; Pv S. Terminal size: 20x6.

| hex | bytes | meaning |
|---|---|---|
| 1b 5b 3f 31 3b 31 53 | ESC [ ? 1 ; 1 S | color registers |
| 1b 5b 3f 31 3b 34 53 | ESC [ ? 1 ; 4 S | most color registers |
| 1b 5b 3f 32 3b 31 53 | ESC [ ? 2 ; 1 S | sixel geometry |
