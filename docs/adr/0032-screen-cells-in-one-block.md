# 0032. The cells of a screen in one block

- Status: accepted (maintainer decision 2026-12-25)
- Date: 2026-12-25
- Requirements touched: NFR-MEM-03 (`AC-MEM-03`), option B of Q-56 (`docs/14`).

## Context

`AC-MEM-03` asks that 70 % of what nine loaded sessions took is returned within 10 s of their end. On Linux 17 to 34 % came back
(17 % in 51802941363, before the runs of the table below; 25 to 34 % in those):
`docs/03` §3 rule 7 lets `malloc_trim` run once in 30 s, and these sessions close just after a release. What `free` returns by
itself is a block that glibc mapped apart from its heap, and the free end of the heap.

Measured on GitHub's `ubuntu-latest` (x86-64, PSS, `cargo xtask memcheck --release`, 34 runs in 51808512039, 51813734816 and
51815518203), with glibc's `M_MMAP_THRESHOLD` set for `ferrumd` through the environment:

| Threshold | Rows as today | Cells in one block |
|---|---|---|
| none (today) | 33, 34, 32, 25 % | 24, 29, 65 % |
| 65 536 | 31, 30, 31 % | 62, 78, 56 % |
| 32 768 | 61, 62, 63, 60 % | **88, 90, 90 %** |
| 16 384 | 63, 65, 65, 65 % | 91, 91, 90 % |

With no reserve at the end of the heap (`M_TOP_PAD` 0) the rows as today gave 62 to 65 %, and with a trim from 4 096 free bytes 64 %.

A walk through the daemon's heap showed what stays. With ten sessions it holds 495 blocks of 3 216 bytes, 1 554 KiB: the 55 rows
of 200 cells of each of the nine. When these close, their blocks are free and almost all in one gap of 1.3 MiB, but a few blocks
of about 100 bytes above it keep it from being the end of the heap. No setting of glibc's changes that reliably.

## Decision

A grid keeps the cells of all its rows in one `Vec<Cell>`, and for each row where its cells start and its flags. For the reference
screen that is one block of 176 000 bytes, which glibc maps apart with a threshold of 32 768, and `free` returns it at once.
A screen below 32 KiB, 80×24 with its 30 720 bytes for one, stays in the heap as before: little beside the history of its session.

The ring stays: scrolling the screen moves its start, and scrolling a region swaps the rows' places, no cells.

This changed one sentence of `docs/02` §3.1, by the maintainer's decision. Before:

> Rows are `Vec<Cell>` in a ring buffer sized to the visible rows only (typically 30–70 rows × 80–250 cols → 40–280 KB per grid).

Now: "The cells of all rows are one `Vec<Cell>`, used as a ring buffer of rows sized to the visible rows only (…)".

It needs the fixed threshold beside it. Neither passes alone.

## Consequences

- `AC-MEM-03` passes on Linux with rule 7 and the 70 % as they are.
- The block itself costs no memory. The threshold does, as each mapping rounds up to a page: the daemon in the reference scenario
  goes from 9.90 to 9.98 MB to 10.09 to 10.14 MB, of the 18 MB it may have; both programs together from 21.11 to 21.30 MB to 21.32
  to 21.39 MB. An idle daemon stays at 3.4 to 3.5 MB (three runs each).
- The block: parse is 1.2 % faster to 3.9 % slower, reflow 1.1 % faster, and all 26 benches are within 10 % (51815518203).
- Both, in turns with the code before them, medians of 4 (51846594712): `ascii_8mib` 7.1 % slower, the other parse benches from 2.1 %
  faster to 1.7 % slower, reflow 2.6 % faster. The page faults of the new mappings are the likely cause of the first.
- Both (51827967588): the echo beside a flood 1.2 % slower (p50, 16 pairs), a key to its frame 22 %
  faster at p50 and 1.7 % slower at p99, scrolling 0.3 % faster at p50 and 2.3 % slower at p99, the window at 60 frames a second.
- A change of the number of rows allocates the block again and copies the rows that stay.
- `ferrum_vt::Row` is now a view of the grid, with `RowMut` to write.

## Alternatives

- **Each row mapped apart**: a page for each row of 3 200 bytes, 27 % more, and 55 mappings a session.
- **glibc without its cache of small blocks** (`glibc.malloc.tcache_count=0`): it can only be set when a process starts, and a live
  block at the end of the heap has the same effect.
- **Another number in `AC-MEM-03` or in rule 7** (option C of Q-56): the maintainer's decision.
