# 0031. The system heap's space-efficient mode on macOS

- Status: PROVISIONAL (branch `window-floor`; for the maintainer to accept)
- Date: 2026-12-24

## Context

`AC-MEM-02` asks for a window with one empty session below 22 MB. On the maintainer's Mac (Apple M2, macOS 27.0.1) it took
22.9 MB behind another app and 24.9 MB in front. A `winit` window with a menu and nothing of Ferrum
(`crates/ferrum-app/examples/window_floor.rs`) takes 18.5 MB in front, and one surface of 1440x900 adds 5.2 MB.

`vmmap` on that bare window: `AppKit` and what it loads have 5.2 MB of live blocks in 10 MB of heap. The rest is memory they freed,
which the system's allocator keeps. Asking for it at run time (`malloc_zone_pressure_relief`) returns 0 bytes.

## Decision

`ferrum` runs with the allocator's space-efficient mode (`MallocSpaceEfficient=1` in the environment), in which it gives the pages it
frees back to the system. The allocator reads its settings only when a process starts:

- `ferrum` starts over once, first thing in `main`, by `exec`: the same program, arguments and process id
  (`ferrum_platform::memory::use_compact_system_heap`). With the setting there it goes on, and removes it, so that `ferrumd`, the
  shells and every other program never inherit it.
- `LSEnvironment` in the `Info.plist` of `Ferrum.app` has the setting, so a start from Finder or the Dock needs no second start.

The Rust code keeps `mimalloc` (ADR 0016). `ferrumd` and the helpers are not changed: they load no `AppKit` window for long.

## Consequences

- Numbers: `PROGRESS.md`, *The empty window below its limit*.
- The pages given back are free ones: nothing in use leaves the count. If the system does not need them they stay in place, and
  `footprint` lists them as reclaimable.
- A start by the path of the program costs one more load of the libraries, about 4 to 8 ms.
- **The setting is not in Apple's manual page of `malloc`.** A macOS that does not know it ignores it: the window then takes what it
  took before, and `memcheck --idle` tells. Older versions than 27 were not measured.

## Alternatives

- **Only `LSEnvironment`**: nothing for a start from a terminal, and the gates start the program by its path.
- **Strips of surfaces**: the window as rows of layers, each with its own `IOSurface`, where rows that are all alike share a surface
  of one row. Measured in the bare window with the share of rows that hold something in a real empty session (4 of 15 strips of 64
  rows at scale 1, 7 of 29 at scale 2): 1.5 instead of 5.2 MB, and 5.2 instead of 20.8 MB. A window full of text takes 0.5 to 0.7 MB
  more than today. Not done: `docs/11` §3 and ADR 0029 give the window one surface, up to three, and the limit holds without it.
- **The window's color space set to sRGB**: 0.4 MB less, but it changes how colors are converted. Not done.
- Window tabs off, no restoration, no separator, no shadow, no images in menus: nothing beyond the noise. Without a menu bar 0.3 to
  0.7 MB, against `docs/11` §3.
