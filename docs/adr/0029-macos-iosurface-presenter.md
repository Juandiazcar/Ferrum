# 0029. macOS window presenter on IOSurface

- Status: accepted
- Date: 2026-12-15 (maintainer decisions Q-49, 2026-12-15, delegated to the lead: the presenter,
  then option B on how many surfaces and how a frame waits); amended 2026-12-16 (maintainer
  decision Q-49, 2026-12-16, delegated to the lead: a surface the compositor reads is never
  purgeable)

## Context

`AC-MEM-01` (the reference scenario, UI plus daemon, under 50 MB) failed on the maintainer's Mac
(Apple M2) and in 4 of 11 runs of the hosted macOS runner at the WP-08 tip (Q-38). The decision of
2026-12-11 asked for the M2 scenario at or under 45 MB.

Measured on the M2 at the WP-08 tip `4aff07f` (release builds, `cargo xtask memcheck`,
`phys_footprint`): UI plus daemon 55.6, 55.1, 56.6, 57.0, 60.4 MB (the UI 42.7 to 48.2 MB). The
UI's `footprint -v` in the filled scenario:

| Category | Bytes | What it is |
|---|---|---|
| IOAccelerator | 22–28 MB | one in-process GPU heap holding 4–5 window-sized textures |
| CoreAnimation | 5.26 MB | Core Animation's shared-memory copy of the frame |
| Malloc Large | 5.2 MB | `softbuffer`'s frame `Vec` |
| Malloc Small | 7.4 MB | the heap |

(`mimalloc` marks its memory with the same tag, so a few MB of that line are the Rust heap.)

The IOAccelerator memory is already there at the startup sample, a few presents after the first
frame; it does not come from the fill. `softbuffer` 0.4.8 (the latest stable) presents on macOS
by allocating a new `Vec` for every frame (`buffer_mut`), wrapping it in a `CGImage` and setting
it as a `CALayer`'s contents (`src/backends/cg.rs`). Core Animation copies the image into shared
memory and uploads it into a new texture each frame. Upstream records the same:
`rust-windowing/softbuffer` PR #329, *Use `IOSurface` on macOS/iOS* (open, not merged), states
that "QuartzCore was copying from the `CGImageProvider` internally", and PR #343 (merged, not
released) reuses the `Vec` instead of allocating one per frame.

## Decision

The window's buffer is `ferrum-platform`'s `WindowPresenter` trait (`docs/04` §5): `softbuffer`
on Linux and Windows, and on macOS `present::macos::LayerPresenter`:

- an opaque `CALayer` added over the window's view, its contents an `IOSurface` (`BGRA`, rows of
  exactly the frame's width, tagged with the device RGB color space, as `softbuffer`'s `CGImage`
  is);
- the renderer paints straight into the surface, locked for the CPU; Core Animation composites the
  surface itself, without a copy;
- a surface the compositor still reads (`IOSurfaceIsInUse`) is never painted, so no frame tears.
  A frame takes a free surface other than the shown one (the most recently shown, the least to
  repaint); with none, a new one is made, up to three, the third only while both others are in
  use; with three in use the frame is not painted (`Presented::Busy`), the view keeps its changes,
  and the frame is asked again one display interval later (`-[NSScreen maximumFramesPerSecond]`,
  1/60 s when unknown) through the event loop's own deadline (`ControlFlow::WaitUntil`), which
  exists only while a frame waits and at most 120 times per frame, after which the frame, its
  changes kept (the view is not painted while it waits), is painted at the next event (output,
  input, focus, the window shown again);
- each frame reports its buffer age (frames since that surface was shown), so the renderer
  repaints only what changed (`softbuffer`'s macOS backend reports age 0, a full repaint, for
  every frame);
- the surfaces not shown are marked purgeable (`IOSurfaceSetPurgeable`, volatile), which the
  process's `phys_footprint` does not count; a surface the system discarded reports age 0; a
  surface the compositor still reads (`IOSurfaceIsInUse`) is never marked purgeable, and is
  released by a bounded check (below);
- the alpha byte of the damage is set opaque at present (Core Animation reads it; the renderer
  leaves it 0, the `0RGB` layout of the other platforms); the color channels are untouched, so the
  pixels are the ones the other platforms present;
- every `unsafe` call is in `ferrum-platform` (`present/layer.rs`, `present/surface.rs`), each with
  a `SAFETY` note; all calls run on the main thread (checked); no thread is added.

Direct dependencies of `ferrum-platform` on macOS, all already in `Cargo.lock` at these versions
through `winit` and `softbuffer` (latest stable on crates.io, checked 2026-12-15; no package is
added to the lockfile): `objc2` 0.6.5, `objc2-core-foundation` 0.3.2, `objc2-core-graphics` 0.3.2,
`objc2-io-surface` 0.3.2, `objc2-quartz-core` 0.3.2, `raw-window-handle` 0.6.2.

### How many surfaces, and how a frame waits

The compositor keeps reading a surface until a newer one is shown. Painting only free surfaces
with at most 2 (the `docs/03` §2 window-surface row said "up to 2 buffers") therefore never ends
the wait: one M2 reference scenario showed 5 frames and 1 361 301 refused presents, and the UI
took 10.0 s of CPU in 10 s of idleness, because on macOS `winit`'s redraw requests come back at
once, not at the display's refresh. With 3 surfaces the wait ends (8 frames shown, 11 436 refused
presents during output, 0 CPU at idle), but retrying through redraw requests still spins while
output runs. Painting a surface still in use (the first version of this presenter: 19 of 42 frames
of one run) can tear (FR-TERM-007, MV-08-10). Options:

- **W1** (Q-49's second option A): 3 surfaces and retries paced by `NSView.displayLink` (`CADisplayLink`, main run loop, no
  thread): needs macOS 14, above the macOS 12 minimum of `docs/11` §3.
- **W2** (Q-49's second option B): 3 surfaces and a one-shot deadline one display interval ahead in the event loop, only
  while a frame waits. **Chosen** (maintainer decision 2026-12-15, delegated to the lead): it keeps
  macOS 12, adds no thread, and is not an idle wakeup: no deadline exists unless a frame waits.
- **W3** (option C): 2 surfaces, painting the one still in use: tears.
- **W4** (option D): `softbuffer` on macOS: over the gate.

`CVDisplayLink` runs a thread of its own (`docs/02` §5 allows the main thread and one IPC thread).

### A surface the compositor still reads (amended 2026-12-16)

The presenter first marked every surface but the shown one purgeable at each present, including
the one the compositor still read. Under memory pressure the system discards a volatile surface's
pixels even while it is in use: `ferrum-platform` `tests/present.rs`
`a_surface_the_compositor_reads_is_never_painted` failed on the M2 with the read surface in use,
its purgeable state `kIOSurfacePurgeableEmpty` and all its pixels 0 (16 `yes` plus
`memory_pressure -l critical`: 3 of 150 and 6 of 300 runs failed; CPU load alone: 0 of 100). The
same purge of a surface the compositor reads is a blank frame (FR-TERM-007, MV-08-10).

- **Decision** (maintainer decision 2026-12-16, delegated to the lead): a surface the compositor
  still reads is never marked purgeable. After a frame shown or unchanged, the app asks the
  presenter to release the spare surfaces (`WindowPresenter::release_spares`); while one is still
  read, it asks again one display interval later through the same event-loop deadline as a
  waiting frame (`ControlFlow::WaitUntil`), a one-shot deadline that exists only while such a
  surface is kept, at most 120 times (`MAX_RETRIES`) after a frame, then at the next frame. It
  never wakes periodically and adds no thread (`AC-PERF-06`).
- Rejected: keeping such a surface until the next frame only. At rest no frame comes, so the
  window kept up to three frames of pixels (memcheck on the M2 46.3–47.2 MB, over the 45 MB
  target). Rejected: changing only the test (reading the surface back before the system can purge
  it), which leaves the purge of a surface on screen.

## Alternatives rejected to the presenter

The presenter itself is Q-49's first option A.

- **P2** (Q-49's first option B): wait for a `softbuffer` release with PR #329. No release date; #329 was open at the time
  of the decision. The M2 stays over the gate meanwhile. When it ships, it is measured against this
  presenter.
- **P3** (Q-49's first option C): cut only what `softbuffer`'s path allows. Presenting through `request_redraw` (paced by
  the platform) instead of on each daemon frame changed nothing: 61.7 MB combined. The text path's
  per-size state outside the glyph cache is 19 KB for 64 sizes (`ferrum-render`
  `tests/text_size_memory.rs`, Q-47). The texture pool is Core Animation's and stays with any
  `CGImage` presenter.

## Consequences

- Measured on the M2 (release, `cargo xtask memcheck`, `phys_footprint`, UI plus daemon, the
  window visible at every sample, 1-minute load 3.4–7.2): 36.9, 41.6, 36.9, 41.4 and 36.4 MB;
  three more runs that also sampled idle wakeups: 41.4, 36.1 and 40.5 MB. During each fill 2–4
  presents were refused and 1–2 deadlines fired. After the output stopped the UI used no CPU
  time in any run (`ps` and `top`); `top -stats idlew` read 0 idle wakeups in each of four 15 s
  intervals of one run, and 2 in the single 30 s interval of two other runs (at `4aff07f`: 0). Every earlier run of each version is in `PROGRESS.md`.
- Keystroke to frame-ready on the M2 (`cargo xtask latency --against 4aff07f`, 6 pairs): p50
  0.23–0.48 ms, p99 1.22–10.20 ms (one run over the 10 ms target), against p50 0.96–1.66 ms and
  p99 2.45–10.81 ms at `4aff07f`.
- The macOS window keeps one frame of pixels at rest (5.2 MB at 1440×900, scale 1); the other
  surfaces are purgeable, and a second one counted at the sample makes 10.4 MB, within the
  10.5 MB window-surface row of `docs/03` §2.
- The composited window by eye is MV-08-10 (`docs/manual-verification.md`).
- A later `softbuffer` with zero-copy `IOSurface` presentation would let macOS return to it; that
  is a new decision with its own measurements.
