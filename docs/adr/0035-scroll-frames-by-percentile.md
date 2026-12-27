# 0035. The frames of a scroll have a percentile and a maximum

- Status: accepted (maintainer decision 2026-12-27, `docs/14` Q-58)
- Date: 2026-12-27

## Context

`docs/03` §4 asked for every frame of a scroll through 10 000 lines within 4 ms. A frame is timed from the notch, so three threads of two
processes have to be woken for it, and macOS does that some milliseconds late now and then.

Measured with `cargo xtask scroll`, 3 334 frames a run, Apple M2, on battery:

| | Frames over 4 ms, by run | Slowest |
|---|---|---|
| `main` (4e11ce79) | 23 | 18.46 ms |
| With the causes in Ferrum fixed | 0, 4, 1, 3, 1, 3, 0 | 11.18 ms |
| The same, with a real-time policy for the three threads, last form | 0, 0, 0, 0, 0 | 3.93 ms |

Earlier forms of that policy had 0 to 2 frames over in 15 runs, 8 of them with one or two, and one frame of 18.76 ms, whose cause is not
known.

## Decision

At least 99.8 % of the frames take 4 ms at most, and none takes more than 20 ms. `cargo xtask scroll` checks both. On hosted runners the
ceiling of `docs/08` §8, twice the target, is twice both times.

## Consequences

- 6 of the 3 334 frames of a run may be over 4 ms; the most measured is 4.
- A display of 60 Hz shows a frame each 16.7 ms: one that takes longer is seen as a short skip.
- No thread of Ferrum goes before those of other programs, and there is no new `unsafe`.

## Alternatives

- **The real-time policy of macOS (`THREAD_TIME_CONSTRAINT_POLICY`): turned down by the maintainer.** It met the old limit in the last 5
  runs, with four `unsafe` calls to the scheduler.
- The highest ordinary class of threads: tried, they were still woken late.
- To time only the paint, as `NFR-PERF-03` does: it would hide what the user waits for.
