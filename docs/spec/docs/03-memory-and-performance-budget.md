# 03 — Memory and Performance Budget

This file defines the numbers that decide whether a change may merge. The figures marked **(to validate)** are design estimates; spikes S1–S3 in `docs/12` replace them with measurements in the first work packages, and this file is then updated with the measured values. The per-session scrollback lines of §2 carry the S1 measurements (`docs/adr/0024-scrollback-memory-model-measurements.md`); the UI rows for process base, window surface, glyph cache, fonts and chrome tiles carry the S3 measurements (`docs/adr/0025-render-pipeline-measurements.md`); every other figure is still to validate.

## 1. The reference scenario (`AC-MEM-01`)

| Item | Value |
|---|---|
| Processes counted | `ferrum` (UI) + `ferrumd` (daemon). **Child processes (shells, agent CLIs) are excluded.** |
| Sessions | 10, each sized to the reference window's grid (≈ 200×55); only 1–4 are visible at a time, the rest are background sessions |
| Scrollback | 10 000 lines per session, **filled** (feed 12 000 lines, then verify 10 000 retained) |
| Content | Deterministic fixture mix: 35 % colored lines (≈ 4 SGR runs), average 70 visible columns, 5 % non-ASCII incl. CJK/emoji, 2 % very long lines (300+ cols) |
| Window | 1440×900 logical pixels at scale factor 1.0 (Linux CI under Xvfb; manual on macOS/Windows) |
| State | Steady state: 10 s of idleness after the fill; no images; default theme and font |
| Metric | Sum of per-process **PSS** (Linux), **phys_footprint** (macOS, as shown by Activity Monitor), **Private Working Set** (Windows, as Task Manager) |
| Gate | **Sum < 50 MB.** CI warns at ≥ 45 MB and fails at ≥ 50 MB |

A second gate, `AC-MEM-04`, handles HiDPI honestly: the window surface (framebuffer) is owned by the OS compositor path and grows with the pixel count (1440×900 at 2× is ≈ 20.7 MB *per buffer*). Therefore the gate at scale ≥ 1.5 is: **total minus window-surface bytes < 42 MB**, and the report prints both numbers. Techniques to keep the surface small are in §5.

## 2. Budget table (design)

| Component | Allowance | Expected (to validate) / measured | Notes |
|---|---|---|---|
| **Daemon** | **≤ 18 MB** | ≈ 11–14 MB | 16 MB of components + 2 MB reserve |
| – process base (binary pages, libc, thread stacks) | 3.0 | 2.5 | no async runtime, 2 threads |
| – per session live grid (≈ 200×55×16 B) | 0.25 | **0.176 measured** (S1, ADR 0024) | alt screen grid allocated lazily |
| – per session hot chunk (1 024 lines × ≈ 75 B) | 0.10 | **0.086 measured** with bounded buffer growth (plain `Vec` doubling: 0.088–0.152, over the allowance, so bounded growth is required; ADR 0024) | uncompressed; 75 B/row raw measured; includes the 4 KiB line-offset index. WP-01 product code, fixture generator: 0.0857-0.0858 measured (`tests/memory_budget.rs`, allowance asserted) |
| – per session sealed chunks (≈ 9 000 lines) | 0.36 | **0.35 measured** on the synthetic reference mix; 0.52 on real prose and 0.70 on random text, both over the allowance (allowances unchanged by maintainer decision Q-17: WP-01 re-measures, the WP-08 gate decides) | LZ4 ratio measured 2.0× (mixed), 1.35× (prose), 1.0× (random); the earlier 2.5–4× expectation is not supported. WP-01 product code, fixture generator (`cargo run --release -p ferrum-scrollback --example memory_report`, 3 seeds): 0.338-0.343 MB on the reference mix, 0.706-0.709 MB on random ASCII (still over; unchanged Q-17 decision). Allowance lowered from 0.45 to 0.36 MB by maintainer decision Q-26 (amended 2026-11-23) to pay for the second pending chunk: the reference mix measures 0.338-0.343 MB with the product code (`memory_report` example, M2, seeds 1-3, round-3 tip with `MAX_PENDING_CHUNKS` = 2), so 0.36 keeps 0.017 MB of margin; prose and random text were already over 0.45 (Q-17) and stay over |
| – per session pending chunks (worker seal) | 0.18 | **0.086 measured** in steady state with a worker that keeps up (one pooled buffer); at most **0.172** (two full chunk buffers of 0.086 MB: the chunks waiting for the worker and the pooled buffers of the next hot chunks; `MAX_PENDING_CHUNKS` = 2) | maintainer decision Q-26 (amended 2026-11-23), ADR 0028 decision 8; the 0.09 MB of the second chunk comes from the sealed chunks line (0.45 -> 0.36), so the per-session allowance stays 1.0 MB: 0.25 grid + 0.10 hot + 0.36 sealed + 0.18 pending + 0.11 misc = 1.00 MB. Asserted by `ferrum-scrollback` `tests/memory_budget.rs` with and without a worker |
| – per session misc (style table, parser, PTY buffers, indices) | 0.11 | **0.069 measured** (64 KiB read buffer, style table, scratch) | write queue, alt screen, hyperlink table not yet measured; parser state is on the stack. WP-02: the summary of the extra ids of the history (`ferrum-vt` `history_extras.rs`, counted in `Extras::capacity_bytes`) is 11 blocks of 512 B plus a 512 B union, 6 144 B, for 10 000 lines. WP-01 product code: the crate's own part (style table, encoder scratch) is 0.0009 MB; the shared LZ4 scratch is 0.107 MB, reported separately |
| – 10 sessions subtotal (10 × 1.0) | 10.0 | **6.8 measured** (10 × 0.684, reference mix); 8.5 prose; 10.3 random (over the allowance) | `dhat`-measured per-session bytes, ADR 0024 (measured before the pending chunk line, Q-26); per-session allowance 0.25 grid + 0.10 hot + 0.36 sealed + 0.18 pending + 0.11 misc = 1.00 MB |
| – allocator slack / fragmentation | 3.0 | 2–3 | S2 (ADR 0016) measured whole-process memory per allocator, not the slack alone: requested bytes are not comparable with resident bytes, so the slack stays an estimate; allocator choice per OS is in ADR 0016 |
| **UI** | **≤ 26 MB** | ≈ 19–24 MB | 24 MB of components + 2 MB reserve |
| – process base (binary, libwayland/X11, xkb; no fontconfig) | 4.5 | **measured lower bound** (S3 spike, no UI toolkit, window created, MiB): Linux X11 4.6–4.7 PSS, Linux Wayland 2.6–2.7 PSS, Windows 1.8 Private WS, **macOS 10.6–10.7 phys_footprint (over the allowance; unchanged by Q-20, a real-Mac run decides)** (ADR 0025) | the product UI adds its toolkit and chrome on top |
| – window surface at 1440×900@1x (up to 2 buffers; on macOS up to 3 `IOSurface`s, those not shown purgeable, never one the compositor still reads (`IOSurfaceIsInUse`): it is checked again one display interval later through the waiting frame's deadline, only while one is kept and at most 120 times after a frame) | 10.5 | **measured** (S3, ADR 0025, MiB, one 5.18 MB buffer = 4.94 MiB): Windows 5.1 (single buffer); Linux X11 2.6 PSS (half of the 4.94 mapped, the rest is charged to the X server); Linux Wayland 5.0–7.5 PSS after 4 presents (two `wl_shm` buffers, 9.9 MiB mapped); macOS 2.5 MiB buffer at a clamped 1024×642 window, not comparable; macOS `IOSurface`s (Q-49, the reference scenario on the M2, `phys_footprint`): 4.95 MiB (one surface counted) or 9.91 MiB (a second one counted at the sample), the purgeable ones not counted | OS-owned; see §5; at 2880×1800: Windows 19.8–19.9, X11 10.0 PSS (19.8 mapped), Wayland 29.7–29.8 PSS at idle and 39.7–39.8 right after the presents (39.6 mapped) |
| – glyph cache | 3.0 | **0.0096 measured** (10 032 B for 94 ASCII glyphs, one size and weight); working set with CJK, emoji and weights not yet measured (ADR 0025) | bounded LRU; the spike cache is unbounded |
| – fonts (mmap'd, only touched pages count) | 1.5 | **0.3–0.9 measured** (S3: JetBrains Mono variable, 0.29 MiB file; resident delta for font plus glyph cache, MiB: Windows 0.33–0.34, macOS 0.26–0.28, Linux X11 0.74–0.84, Wayland 0.80–0.88) (ADR 0025) | |
| – viewport caches (≤ 4 visible sessions) | 1.5 | 0.6 | encoded rows only |
| – UI chrome tiles + widget state | 1.5 | **0.84 MiB measured for tiles only** (24 button tiles 240×32 plus 4 shadow tiles 96×96 as `tiny-skia` pixmaps; resident delta 0.64–1.28 MiB on Windows, X11 and macOS); widget state not yet built (ADR 0025) | |
| – allocator slack | 1.5 | 1.2 | |
| **Image cache (elastic, off in the reference scenario)** | **+3 MB cap** | 0 | hard cap, LRU eviction; only grows when images are displayed |
| **Total allowance** | **≤ 44 MB** (≤ 47 MB with images in use) | ≈ 30–38 MB | 3–6 MB of headroom against the 50 MB gate |

If a component exceeds its allowance in a PR, the PR must either shrink something else or update this table with an ADR approved by the maintainer.

## 3. Design rules that make the budget possible

1. **Scrollback is never stored as cells.** It is encoded text + style runs, chunk-compressed (`docs/02` §3.2). This alone is the difference between ~8 MB and ~290 MB for 100 000 lines.
2. **The UI holds only visible rows.** Hidden sessions cost the UI nothing.
3. **One copy of each thing.** The daemon owns terminal state; the UI never mirrors scrollback.
4. **Every cache has a hard cap and an eviction policy** (glyphs, images, hyperlink tables, search results, layout caches). No unbounded `HashMap`/`Vec` that grows with session output.
5. **Interning.** Styles, hyperlink URIs, grapheme clusters, and cwd strings are interned per session.
6. **Small-by-default containers**: `SmallVec`, `CompactString` only where profiling shows wins; plain `Box<[T]>` for sealed data.
7. **Return memory.** After large operations (reflow, search, compression), shrink buffers (`shrink_to_fit` on pooled buffers above a threshold) and, on Linux/glibc, call `malloc_trim(0)` at most once per 30 s when the daemon is idle. If `mimalloc`/`jemalloc` wins in S2, use its purge APIs instead.
8. **No per-frame allocation.** Paint and parse loops reuse scratch buffers owned by long-lived structs. Verified by `dhat` tests (§6).
9. **Thread stacks are small and explicit** (256–512 KiB) because every thread has a name and a bounded job.
10. **Binary size is memory.** `opt-level = 3` only in hot crates (`ferrum-vt`, `ferrum-scrollback`, `ferrum-render`); `opt-level = "s"` for UI chrome and glue if it measurably reduces resident size without hurting latency; LTO fat, `codegen-units = 1`, `strip = "symbols"`.
11. **Optional features cost nothing when unused**: kitty graphics/sixel code paths allocate their caches on first use; spill files are created on first spill; Phase 2 crates are not instantiated unless enabled.

## 4. Performance budget (latency and throughput)

| ID | Metric | Target | Method |
|---|---|---|---|
| NFR-PERF-01 | Keystroke → frame-ready (in-process) | p50 ≤ 4 ms, p99 ≤ 10 ms | bench harness: write byte to fake PTY echo, time until renderer reports frame ready |
| NFR-PERF-02 | Parse throughput | ≥ 400 MB/s ASCII; ≥ 120 MB/s SGR-heavy | `criterion` bench on `ferrum-vt` over fixtures, single core. ASCII with the scrollback push: optimized as far as reasonable and the measured result accepted (maintainer decision Q-28, `docs/14` §2) |
| NFR-PERF-03 | Full-screen repaint 200×60 | ≤ 2.5 ms CPU | `criterion` bench on `ferrum-render` |
| NFR-PERF-04 | 20 sessions, one flooding (`yes`) | other sessions p99 ≤ 10 ms; UI ≥ 60 fps | scripted integration bench |
| NFR-PERF-05 | Cold start to first frame | ≤ 120 ms warm daemon / ≤ 250 ms cold | harness timestamps |
| NFR-PERF-06 | Idle CPU | 0.0 % (no wakeups) | `perf stat`/`powermetrics`-style check; assert no timers fire when idle |
| — | Scrollback search over 10 000 lines | ≤ 15 ms | bench |
| — | Reflow of 10 000 lines on resize | ≤ 40 ms, interruptible, UI keeps painting | bench |
| — | Scroll with wheel through 10 000 lines | ≥ 99.8 % of the frames ≤ 4 ms, none > 20 ms (ADR 0035) | bench |

Relative reference: where an absolute target is hard to justify, the harness also reports the ratio against `alacritty` built from source on the same machine for `cat` of a 100 MB file; the goal is ≤ 1.5× Alacritty's wall time. This ratio is informational, not a gate.

**Honesty note:** end-to-end display latency (key press to photons) depends on compositor and monitor and cannot be gated in CI. It is measured manually with a Typometer-style tool before each minor release and recorded in the release notes.

## 5. Window-surface memory (the HiDPI problem)

Pixel buffers cost `width × height × 4` bytes per buffer:

| Window (physical px) | Per buffer | 2 buffers |
|---|---|---|
| 1440×900 | 5.2 MB | 10.4 MB |
| 1920×1080 | 8.3 MB | 16.6 MB |
| 2880×1800 (1440×900 @2x) | 20.7 MB | 41.5 MB |
| 3840×2160 | 33.2 MB | 66.4 MB |

Mitigations, in order:
1. Render **directly into the OS-provided buffer** (no separate pixmap).
2. Use damage-limited presentation (`present_with_damage`) so only dirty rects are written.
3. Prefer single-buffer paths where the platform allows it; where the platform double-buffers, nothing can be done and the gate accounts for it (`AC-MEM-04`).
4. Release/shrink the surface when the window is minimized or fully occluded.
5. Optional setting "Compact rendering" (off by default): render at reduced resolution and scale up; documented as a trade-off for 4K displays.

This is the one place where the "< 50 MB" promise can be physically impossible for very large windows, regardless of code quality. The docs and release notes must say so plainly.

## 6. How the numbers are enforced

| Check | Tool | Where |
|---|---|---|
| Combined PSS in the reference scenario | `cargo xtask memcheck` | CI on 3 OS (Linux gated automatically; macOS/Windows gated with their own metric) |
| 60-minute soak, random output + resizes + attach/detach | `cargo xtask soak` | nightly CI, fail if combined growth > 1 MB/h after warm-up |
| Per-frame/per-parse allocation count | `dhat` heap tests in `ferrum-vt` and `ferrum-render` | unit tests: steady-state alloc count must be 0 |
| Binary size | `cargo bloat`-style report in CI | informational, fail if > +5 % vs `main` without label `size-ok` |
| Throughput/latency regression | `criterion` + baseline file in `benches/baselines/` | fail if > +10 % slower than baseline (same runner class) |

CI timing numbers are noisy on shared runners: gates for latency use a *relative* comparison against the previous `main` commit run on the same job, plus loose absolute ceilings; memory gates are absolute because memory is deterministic.

## 7. Allocator decision (spike S2)

Candidates: system allocator (glibc `malloc` with `mallopt(M_ARENA_MAX=1)` on Linux, system allocators on macOS/Windows), `mimalloc` (0.1.52), `tikv-jemallocator` (0.7.0). Measure combined PSS in the reference scenario and parse throughput. Choose the lowest steady-state memory with throughput within 10 % of the best. Record the result in an ADR. Allocator choice is made once, in the composition roots (`ferrum-app`, `ferrumd`), never in libraries.

**Decision (ADR 0016, spike S2):** Linux and Windows keep the system allocator (no `M_ARENA_MAX`, which showed no effect on the single-threaded S2 workload); macOS uses `mimalloc`; `tikv-jemallocator` is not applicable on Windows MSVC and was not chosen elsewhere. Purge/trim effects were not measured (they need `unsafe`); the `malloc_trim` policy of §3 rule 7 stays as written.
