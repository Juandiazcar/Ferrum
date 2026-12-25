# graphics_attributes / malformed

Setting fails (3), and an unknown item (1) or action (2) is an error.

Reference: xterm ctlseqs: CSI ? Pi ; Pa ; Pv S. Terminal size: 20x6.

| hex | bytes | meaning |
|---|---|---|
| 1b 5b 3f 31 3b 33 3b 31 36 53 | ESC [ ? 1 ; 3 ; 1 6 S | set the registers |
| 1b 5b 3f 32 3b 39 53 | ESC [ ? 2 ; 9 S | unknown action |
| 1b 5b 3f 33 3b 31 53 | ESC [ ? 3 ; 1 S | ReGIS: unknown item |
| 1b 5b 3f 53 | ESC [ ? S | no parameters |
