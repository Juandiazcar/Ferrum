# 0033. The rest gate asks for Ferrum's threads on Windows

- Status: accepted (maintainer decision 2026-12-25)
- Date: 2026-12-25

## Context

`AC-PERF-06` asks for 30 s in which no thread of an idle `ferrum` and `ferrumd` wakes. To see slower timers too, `cargo xtask idle` asked
for 120 s of the window in view (Q-30, `LONG_QUIET`). On Windows that never passed.

A kernel trace there (context switches with stacks, from before the start to second 363) shows whose the wake-ups are. None of the
seven threads of Ferrum ran once after second 20. What ran, inside both processes, were threads that Windows makes in every process:

| Second | Thread | Why |
|---|---|---|
| 32, 62, 69 | `ntdll` thread pool, from the start of the process | the pool ends its idle threads |
| 66, 125 | `combase` RPC worker | its own wait ends, then the thread |
| 92 | `ntdll` thread pool | `rpcrt4!PerformGarbageCollection`, a timer of the RPC library |
| 203 | the same threads | the pool ends them after 111 s |
| 302 | `ntdll` thread pool | timers; whose was not found out |

## Decision

For the window in view, the gate asks on Windows for both of these, which need not be the same time:

- 30 s without a wake-up of any thread, the system's included, as `AC-PERF-06` says and as everywhere;
- 120 s without a wake-up of a thread of Ferrum.

macOS and Linux keep 120 s for all threads. The other states ask for 30 s of all threads on every system, as before.

A thread is the system's only if it started in `ntdll` or `combase`. Any other is Ferrum's, also one that nothing is known about.

## Consequences

- **What the gate cannot see**: a timer of over 30 s that Ferrum sets in the thread pool of Windows looks like the system's. Ferrum
  sets none, and must not. The wake-ups of all threads are printed until the watch ends, so one would show in the log.
- With a timer of 60 s in a thread of `ferrum`, the gate failed on `windows-latest`: the 120 s see what the 30 s do not. Without it,
  it passed 3 of 3 times.

## Alternatives

- 120 s of all threads on Windows too: Ferrum cannot meet it, as it does not make those threads.
- 30 s only on Windows: a slower timer of Ferrum's own threads would pass there.
