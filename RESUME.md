# RESUME — session handoff

Handoff document so a new AI session (or a human) can pick up the work exactly where it stopped.
It is updated at every milestone (merge, WP state change, agent launch) and before a session's
context runs out. `PROGRESS.md` remains the per-WP record; this file is the "how to resume" view.

Last update: 2026-12-16: WP-00..WP-10 and the memory work item merged; WP-11 in audit fixes.

## 1. How to resume (paste into a new Claude Code session, working directory `Ferrum/`)

```
Read RESUME.md, CLAUDE.md, PROGRESS.md and docs/spec/ (README → docs/00 → 01 → 03 → 02 → 05 → 06 → 12).
Follow the workflow in RESUME.md §3 from the point in §5. You (Opus) audit and merge;
Opus subagents implement. Ask the maintainer only on real doubts.
```

## 2. Project

- Ferrum: Rust terminal emulator, CPU-rendered, < 50 MB RAM with 10 sessions × 10k lines.
  Daemon (`ferrumd`) owns sessions/VT/scrollback; thin UI (`ferrum`).
- Repository: https://github.com/Juandiazcar/Ferrum.
- Spec: `docs/spec/`. Work order: `docs/spec/docs/12-build-order.md`.
- Agent manual: `CLAUDE.md`. Project skills: `.claude/skills/ferrum-{wp,audit,git,deps}`.
- ADRs: `docs/adr/` (0001, 0016, 0022–0029). Resolved decisions: `docs/spec/docs/14-risks-and-decisions.md` §2
  (next free open-question number: Q-53; the WP-11 stack records Q-50 to Q-52, so check `docs/14` on `main` first).

## 3. Workflow (agreed with the maintainer)

1. **Opus 5.5 subagents implement** each WP/spike in `docs/12` order (Agent tool, `model: "opus"`,
   background, in a git worktree of this repo). Parallel only when WPs are independent. Auditor subagents
   also run on Opus. (Maintainer decision 2026-11-23; before that implementers ran on Sonnet.)
2. **Opus audits** every PR against the spec (`ferrum-audit` skill): reads the full diff, re-runs
   `cargo xtask check`, the MSRV check (1.97), benches/memcheck/dhat when relevant, checks commits and CI.
   Never accepts a number it did not see produced.
3. **One audit per change, one verification** (maintainer rule 2026-11-23, `ferrum-audit` skill): the audit
   covers only the change's diff against `main` (never the whole app) and is exhaustive in one pass (every file,
   line by line, all findings at once). Blockers go back to the subagent with file:line and the spec clause.
   After the fixes, ONE verification checks only the listed findings, the code the fix commits add, and the
   gates. It is never a new full audit; something it finds outside that scope is fixed in the same batch.
4. Zero blockers and CI green on all three OS → Opus squash-merges and posts the audit result on the PR.
5. Continue WP after WP autonomously. Stop and ask only for real doubts, spec conflicts,
   maintainer decisions, or irreversible actions.

### Maintainer hard rules

- **No `Co-Authored-By:` trailer and no "Generated with" line** in any commit or PR (subagents are told too).
  Commits use `git commit -s` (DCO).
- **The spec audit is mandatory, strict and literal. No exceptions, ever.** Any deviation blocks the merge.
  Only the maintainer changes the spec (ADR or `docs/14`).
- `main` is protected: branches + PR + squash merge only. Never push or force-push `main`.
- Maintainer personal data (e.g. email) is private: never send it to external services.
- Repository content is English only.
- **The spec is followed to the letter** (2026-11-24): never edit `docs/spec/` to add exceptions, deviations or
  rationale; the code changes instead. OS behavior is identical unless `docs/11` §5 lists the difference. Only
  real maintainer decisions are recorded (`docs/14` §2).
- Every user-facing value the spec does not fix is a setting; internal caps are named constants with a reason,
  all listed in the Q-30 row (Q-30).
- The maintainer does not run benches: agents measure on hosted runners (Q-27 amended) and on the maintainer's
  Mac, Apple M2 (Q-35).

### Technical rules checked in every audit

`forbid(unsafe_code)` except pty/platform/render · no unwrap/expect/panic/indexing panics in non-test code ·
no prints outside an output module · functions ≤ ~40 lines and ≤ 4 params, no bool flag params (enums) ·
files ≤ ~400 lines, no `mod.rs` · narrow `#[allow]` with a reason/INVARIANT · every dependency: latest stable
verified on crates.io, `default-features = false`, recorded in `docs/07` · internal path deps carry
`version = "0.1.0"` · CI uses `--locked` · atomic commits, Conventional Commits with a real scope ·
`Q-NN` only for real spec conflicts (no self-chosen defaults, no PROVISIONAL).

### Stacked PR trap (learned)

GitHub closes a stacked PR when its base branch is deleted, and `gh pr merge` on an upper PR merges into its
stacked base, not `main`. Merge one at a time: before merging N run `gh pr edit <N+1> --base main`; after the
merge run `git rebase --onto origin/main <ORIGINAL tip of N> <N+1>` (snapshot every branch tip before the first
merge, never the rebased one), push, wait for CI, merge. A PR BEHIND `main` is rebased on `main` first; a branch
checked out in another worktree is detached there first. Never loop the chain blindly. Each subagent gets its own
scratch folder (shared ones got overwritten).

### CI runners (learned)

- Hosted macOS runners are often unassigned. `enforce_admins` is on, so `--admin` cannot bypass a required check
  that is cancelled or queued: the required `test (macos-latest)` must actually pass. Rerun it until a runner picks
  it up.
- Timing jobs (latency, benches) run on the maintainer's M2 only when the 1-minute load (`uptime`) is below 8.

## 4. Status (2026-12-16)

Done and on `main`: WP-00 bootstrap, spikes S1–S4, WP-01 `ferrum-scrollback` (#9–#16), WP-02 `ferrum-vt`
(#36–#53, #55), WP-04 `ferrum-config` + `ferrum-project` (#57–#60), WP-05 `ferrum-pty` (#62–#64), WP-03
`ferrum-proto` (#65–#67), dhat harness fix (#89), WP-06 `ferrum-daemon` (#90–#96), WP-07 `ferrum-render`
(#99, #108, #100–#103, #109, #104, #105), serde/serde_json advisories bump (#117), daemon grace-test fix (#112),
ASan PTY memory-gate fix (#118), Q-37 record (#113), Miri one job per crate (#115), WP-08 `ferrum-ui` +
`ferrum-app` (#120–#127), WP-09 sidebar and projects (#130–#136), the memory work item (#144–#147: the macOS
`IOSurface`/`CALayer` presenter behind `ferrum-platform`'s `WindowPresenter`, `softbuffer` moved into
`ferrum-platform`, Q-49, ADR 0029), WP-10 splits and layouts (#148, #149, #154, #155, #150, #156, #157, #158, #151,
#152; merged 2026-12-16 after one audit with 20 blockers and one verification with 3 leftovers, all fixed).
CI on `main` was all green after the memory work item (run 49724757715); the run on the WP-10 tip `c793e8c` is in
progress. `memcheck (linux)` is a required check on `main`.

Measured: S1 0.68 MB/session · S2 system allocator on Linux/Windows, mimalloc on macOS · S3 repaint ~1.0 ms
typical / ~2.6–2.8 ms dense (i5-9400) · S4 direct ConPTY via windows-sys · WP-06 `memcheck --daemon-only`
10.5 / 10.7 / 10.3 MB (Linux / macOS / Windows, allowance 18 MB), flood echo p99 ≤ 2.8 ms (gate 10 ms) · WP-07
dense 200×60 repaint 0.91 / 1.11 / 1.02 ms (Windows / Linux / macOS runners), 0.89 ms on the maintainer's M2 ·
MV-S3-1 on the M2: UI `phys_footprint` 12.7 MiB after window creation, 26–39 MiB idle · `AC-MEM-01` (gate 50 MB)
after the memory work item: hosted macOS 31.8 MB `phys_footprint` on `main`, Linux 21.4–21.8 MB PSS, Windows
17.1–17.5 MB; the M2 36.1–41.7 MB (was 55–69 MB) · WP-10 on the M2: combined 36.8–41.7 MB (`PROGRESS.md`).

Decisions taken in WP-02..WP-06: Q-28 (NFR-PERF-02 accepted as measured), Q-29 ProjectId = UUID, Q-30 settings vs
constants, Q-31 one overlapped `pty-io` thread on Windows, Q-32 daemon IPC on mio / `interprocess` only in the UI,
Q-33 Windows child exit on a named `pty-exit` thread, Q-34 flood gate p50 ±10 % (paired runs), p99 absolute,
Q-35 NFR-PERF-03 measured on the maintainer's Mac + hosted runners, Q-36 1 pt = 1 logical px × HiDPI, Q-37 the
UI process base stays 4.5 MB on all three OS (WP-08 must meet it). WP-08..WP-10 and the memory work item: Q-38
to Q-49 are all decided in `docs/14` §2 (Q-40 macOS pane chords, Q-41 *Toggle sidebar* as built, Q-48 ConPTY
resize repaint reconciled, Q-49 the macOS presenter, ADR 0029).

## 5. Exact resume point

- **WP-11 "Selection, clipboard, drag & drop, images"**: Opus implementer in worktree `Ferrum-wt-wp11`, stacked
  PRs #159–#169. The single audit found 21 blockers. Lead decisions: Q-50 (Linux clipboard event-driven on the
  ipc thread via x11rb plus Wayland data-control, no dependency threads), Q-51 (Ctrl+V smart copy/paste on
  Windows only, per `docs/09`), Q-52 (ConPTY drops OSC 52 reads on Windows). Next: the fixes (in progress) → ONE
  verification → stacked merge.
- Open fix PR #170 (in progress): the macOS presenter must not mark a surface the compositor still reads
  purgeable, plus a bounded release check.
- Open PR #153: `version = "0.1.0"` on the fuzz crates' path dependencies.
- Open Dependabot PRs: #138, #139, #140, #142.
- Nothing is waiting on the maintainer.

## 6. What remains (21 WPs total; 11 merged, 10 left: WP-11..WP-20)

- Stage 4: WP-11 (in audit fixes), then WP-12 "Search, prompt navigation, shell integration" (`docs/12`), WP-13 to
  WP-15. Stage 5: WP-16 to WP-20 (release candidate; WP-20 needs the maintainer).

## 7. Initial maintainer instructions (translated from Spanish, intent preserved)

- Read the full Ferrum spec first, then clone https://github.com/Juandiazcar/Ferrum.git.
- Initialize `main` once; after that, work on branches. Read the whole spec, including binaries and templates.
- Develop with subagents running Sonnet; Opus audits everything they do against the spec. (Changed
  2026-11-23: all subagents run on Opus 5.5.)
- Opus merges; in every PR and commit it is forbidden to add itself as co-author.
- Create the project skills before starting development.
- General rule: the spec audit is 100% mandatory and strict; if anything fails even minimally, no exception is
  ever made — everything must comply to the letter.
- Keep going with this workflow, in parallel with subagents where possible; notify the maintainer only
  when there are doubts.
- 2026-11-23: one audit per change, scoped to what was uploaded (not the whole app), exhaustive; fix
  everything; one verification of the fixes that must not surface new findings.

Maintainer decisions already taken: CI jobs arrive with their WP (ADR 0022) · branch protection · daemon→platform
edge (ADR 0023) · Q-17 keep and re-measure · S4 direct windows-sys (ADR 0026) · S3 goal intact on worst case,
helper process for the dialog, maintainer measures on Mac · spill without mmap (ADR 0027) · `version` on
internal deps · cargo hack with `--locked`, without `--no-dev-deps`.
