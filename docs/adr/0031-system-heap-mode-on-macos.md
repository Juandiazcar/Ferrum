# 0031. The system heap's space-efficient mode on macOS

- Status: accepted (maintainer decision 2026-12-25)
- Date: 2026-12-24

## Context

`AC-MEM-02` asks for a window with one empty session below 22 MB. On the maintainer's Mac (Apple M2, macOS 27.0.1) it took
22.9 MB behind another app and 24.9 MB in front. A `winit` window with a menu and nothing of Ferrum
(`crates/ferrum-app/examples/window_floor.rs`) takes 18.5 MB in front, and one surface of 1440x900 adds 5.2 MB.

`vmmap` on that bare window: `AppKit` and what it loads have 5.3 MB of live blocks in 10.2 MB of heap. The rest is memory they freed,
which the system's allocator keeps. Asking for it at run time (`malloc_zone_pressure_relief`) returns 0 bytes.

## Decision

`ferrum` runs with the allocator's space-efficient mode (`MallocSpaceEfficient=1` in the environment), in which it offers the pages it
frees to the system. The allocator reads its settings only when a process starts:

- `ferrum` starts over once by `exec`, right after it read its options and before any other work: the same program, process id and
  environment, and the same arguments after a mark, `--heap-tried` (`ferrum_platform::memory::use_compact_system_heap`).
- A start with the setting goes on and removes it, so that no program it starts inherits it.
- A start with the mark goes on too, whatever became of the setting: nothing in the environment can make it start over again. The
  mark is left out of the arguments that a later `ferrum` gets.
- A process that already had a second thread (a library loaded into it) is left as it is, as changing its environment would not be
  safe. It has no mode then, or, opened from Finder, the mode. The setting is then removed where `ferrumd` starts, so that no shell
  has it; the short-lived helpers of the window inherit it, which changes nothing but how their own heap gives memory back.
- `LSEnvironment` in the `Info.plist` of `Ferrum.app` has the setting, so a start from Finder or the Dock needs no second start. The
  start that follows an update does: `ferrum` removed the setting before it handed over to `ferrum-update`.

The Rust code keeps `mimalloc` (ADR 0016). `ferrumd` and the helpers are not changed: they load no `AppKit` window for long.

## Consequences

- Numbers: `PROGRESS.md`, *The empty window below its limit*.
- **Most of the saving does not leave RAM at once.** The footprint of a window in front with an empty session fell by 4.3 MB (24.86 to
  20.59, two runs each way). About **0.4 MB** of that is gone. About **3.9 MB** stay in RAM, free and marked for macOS to take when it
  needs memory (`footprint` lists them as reclaimable); its resident size went only from 104.0 to 103.6 MB.
- `phys_footprint`, the metric of `docs/03` §1, does not count pages marked so. **With them the window would be at 24.5 MB, above the 22 MB
  of `AC-MEM-02`.** They hold nothing of Ferrum or `AppKit`, and before this change they were free as well, but macOS did not know it and
  under pressure had to compress or swap them. That macOS takes them when memory is short is what the mark means; it was not tried here.
- No cost was found while it runs. With one program and only the mode different, in balanced order: 300 keys 3.02 and 3.07 billion
  instructions (medians of 4 runs without and with it), the flood 127 and 124 billion, 15.0 and 14.7 s of CPU and 57.2 and 57.3
  frames a second (8 runs each). In a profile of the flood the allocator has 5 of some 5500 samples of the main thread.
- A start by the path of the program costs one more load of the libraries, about 4 to 8 ms.
- **The setting is not in Apple's manual page of `malloc`.** A macOS that does not know it ignores it: the window then takes what it
  took before, and `memcheck --idle` tells. Older versions than 27 were not measured.

## Alternatives

- **Only `LSEnvironment`**: nothing for a start from a terminal, and the gates start the program by its path.
- **Strips of surfaces**: the window as rows of layers, each with its own `IOSurface`, where rows that are all alike share a surface
  of one row. Measured in the bare window with the share of rows that hold something in a real empty session (4 of 15 strips of 64
  rows at scale 1, 7 of 29 at scale 2): 1.5 instead of 5.2 MB, and 5.2 instead of 20.8 MB. A window full of text takes 0.5 to 0.7 MB
  more than today. Not done: `docs/11` §3 and ADR 0029 give the window one surface, up to three, and the limit holds without it.
  Maintainer decision 2026-12-25: looked at again after v1.0.
- **The window's color space set to sRGB**: 0.4 MB less, but it changes how colors are converted. Not done.
- Window tabs off, no restoration, no separator, no shadow, no images in menus: nothing beyond the noise. Without a menu bar 0.3 to
  0.7 MB, against `docs/11` §3.
