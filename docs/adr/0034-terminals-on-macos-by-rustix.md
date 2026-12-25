# 0034. Terminals on macOS are opened by `rustix`, within a limit of time

- Status: accepted (maintainer decision 2026-12-25, `docs/14` Q-59); amends decision 2 of ADR 0026 for macOS
- Date: 2026-12-25

## Context

ADR 0026, decision 2, kept `portable-pty` 0.9.0 on Unix and macOS for v1.0, with `rustix` as the way out (`R-05`).

While terminals of any program on the machine are being closed, macOS (Darwin 27.0) mishandles those that open (`R-17`):

| Fault | Seen |
|---|---|
| The grant (`TIOCPTYGRANT`, inside `openpty`) never returns: the kernel has it restarted each time, and no signal ends it | 3 of 5 runs of 12 s with 8 threads that open and close, and 2 of 12 in the verification |
| The open of `/dev/ptmx` fails with the error -6 | about 1 of 20 000 |
| The child cannot take the terminal: `TIOCSCTTY` fails with "not found" | 5 in about 120 000 starts |

The daemon opens terminals on its loop. A grant that never returns freezes every session, for good, and `openpty` gives no way to
reach the descriptor of a call that has not returned. That descriptor is what ends it: once it is `/dev/null` the call fails. In a C
program, a grant that was stuck for 250 ms ended 0.13 ms after another thread did that.

## Decision

On macOS only, `ferrum-pty` does with `rustix` what `openpty` does (`src/unix/open.rs`). Linux keeps `portable-pty`, Windows its own
backend.

- The grant runs on a thread of its own, `pty-grant` (stack of 256 KiB), that lives as long as the call: microseconds.
- Past 250 ms its descriptor becomes `/dev/null`, opened before the grant so that it cannot be missing. The thread ends, and the next
  terminal joins it.
- A terminal that fails, there or when the child takes it, is replaced by a new one, three in all. No program has run by then.

## Consequences

- **The loop, and so every session, can wait up to 0.75 s** when three grants in a row do not return. One gives 0.25 s. `NFR-PERF-04`
  asks for a p99 of 10 ms in the other sessions: one such wait is far over that. Under stress, one grant went past the limit in about
  490 000 terminals opened, and the next one worked. Without the limit the wait has no end.
- A thread is made for each session that starts. `docs/02` §5 does not list it.
- Opening a terminal takes 0.17 ms in the median against 1.02, and starting a session 1.0 against 1.75. That was before
  `/dev/null` was opened first, which adds about 0.06 ms (measured in turns, on a busy machine).
- One `unsafe` call more, `dup2`, in the audited module. No new dependency: `rustix` was there.
- Ferrum maintains these few calls itself on macOS.
- The limit covers the grant only. No other call was ever seen to hang.
- `docs/07`, `docs/11` §3 and §4, `R-05`, `R-17` and ADR 0026 change with it.

## Alternatives

- **Go back to `portable-pty` on macOS and accept the risk: turned down by the maintainer.** It agrees with ADR 0026 as written and needs no thread. A grant that never
  returns then freezes all sessions until `ferrumd` is killed, and they are lost with it. It needs a session to start while other
  terminals close, at rates far over those of a person. The retry when the child cannot take the terminal stays: it does not depend on
  who opens it.
- `portable-pty` on a thread of its own: past the limit nothing can end the call, so each one leaves a thread at a full core.
- The rest is weighed in `R-17`: a worker, or a helper process.
