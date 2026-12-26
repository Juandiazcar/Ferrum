# Contributing to Ferrum

The rules are in the specification; this file is the short version. Read
[`CLAUDE.md`](CLAUDE.md) (it applies to people as well as AI agents) and
[`docs/spec/docs/05-development-rules.md`](docs/spec/docs/05-development-rules.md) and
[`06-git-and-release-workflow.md`](docs/spec/docs/06-git-and-release-workflow.md).

## Setup

1. Install Rust via `rustup`; `rust-toolchain.toml` pins the toolchain.
   [Install](docs/user/install.md) lists the rest.
2. `cargo xtask setup` activates the git hooks and lists missing tools (versions in `docs/spec/docs/07`).
3. `cargo xtask check` runs everything CI runs on your system. It must pass before you push.

## Where things are

`ferrum` is the window and `ferrumd` the background process with the sessions; they talk over a local
socket or pipe. Each crate has a README with what it may depend on.

| Crate (`crates/ferrum-...`) | What it is |
|---|---|
| `vt`, `scrollback` | the terminal: escape sequences, screen, history |
| `pty` | starting programs in a terminal, per system |
| `project`, `config` | projects, settings, themes, shortcuts, export files |
| `proto` | the messages between the two programs |
| `daemon` | `ferrumd` |
| `render` | drawing text and shapes into memory |
| `ui` | sidebar, panes, dialogs and settings, without a window system |
| `platform` | clipboard, folders, connections, showing the picture, per system |
| `app` | `ferrum`: joins them with a real window |
| `testkit` | helpers for tests |

Which crate a change belongs in: [`docs/spec/docs/04`](docs/spec/docs/04-repository-structure.md) §5.

## Commands

| Command | What it does |
|---|---|
| `cargo xtask check` | format, lints, tests, licenses, crate rules, typos and docs; `--fast` for the short one |
| `cargo xtask check-deps` | only the crate rules |
| `cargo xtask bench` | benchmarks, compared with a saved baseline |
| `cargo xtask memcheck` | memory in the reference scenario; `--quick` for the scenario alone, `--daemon-only` without a window, `--hidpi` at the display's scale, `--idle` with one empty session, `--release` after sessions close |
| `cargo xtask flood`, `latency` | response and frame rate while a session floods, and response per keystroke; they open windows, on a quiet computer |
| `cargo xtask startup`, `idle` | time from launch to the first frame, and no wake-ups at rest (about 10 minutes) |
| `cargo xtask scroll` | the slowest frame of the wheel through 10 000 lines, in a window for about a minute |
| `cargo xtask alacritty` | `cat` of 100 MB beside Alacritty, which it builds in the system's temporary folder; informational |
| `cargo xtask dist sizes --against <commit>` | the size of each program against that commit, and of its largest crates with `cargo-bloat` installed; more than 5 % larger fails, unless the pull request has the label `size-ok` |
| `cargo xtask soak --minutes N` | looks for leaks in a long run |
| `cargo xtask dist` | builds the packages of the system you are on into `dist/`; uploads nothing ([what it needs](packaging/linux/README.md) on Linux, [on Windows](packaging/windows/README.md)) |
| `cargo xtask release prepare VERSION --dry-run` | shows what a release would change ([checklist](docs/release/checklist.md)) |

## Run it without touching your own Ferrum

Build both programs and give them folders of their own (keep the run folder's path short: it holds a
socket):

```bash
cargo build -p ferrum-daemon -p ferrum-app --bins
D=$(mktemp -d /tmp/fe.XXXX)
FERRUM_CONFIG_DIR=$D/c FERRUM_DATA_DIR=$D/d FERRUM_STATE_DIR=$D/s FERRUM_RUNTIME_DIR=$D/r \
  target/debug/ferrum
```

With empty folders Ferrum asks GitHub for a new version at the start. To stop it, put `[updates]` and
`check_automatically = false` in `$D/c/settings.toml`, below `schema_version = 1`.

The logs are `ferrum.log` and `ferrumd.log` in the state folder. `FERRUM_TEST_SCRIPT=<file>` drives the
real window without a person: it types, presses shortcuts, waits for text and saves pictures. The steps
are listed in `crates/ferrum-app/src/script.rs`.

## Workflow

- Branch from fresh `main`: `<type>/<scope>-<short-description>`; never push to `main`.
- Conventional Commits, atomic, signed off (`git commit -s`, DCO). The `commit-msg` hook checks it.
- One purpose per PR (about 400 changed lines at most, excluding fixtures and the lockfile); the PR
  title is a Conventional Commit and the PR template is filled in. PRs are squash-merged.
- Tests first; bug fixes include a regression test. No `unwrap`/`expect`/`panic!` outside tests.
- New dependencies follow `docs/spec/docs/05` §10 and `docs/07`: latest stable verified on crates.io,
  `default-features = false`, justified in the PR.
- English only in code, comments, docs and commits.
- A new shortcut, setting or theme goes into `docs/user/`: a test of `ferrum-ui` (`user_docs`) compares
  the tables and prints the one to paste.
- What only a person can check goes into [`docs/manual-verification.md`](docs/manual-verification.md).

Budgets (memory, latency) are requirements, not goals: never loosen a gate to get green; write an ADR.
