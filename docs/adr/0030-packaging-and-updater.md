# 0030. Own packaging command, and an updater in a program of its own

- Status: accepted (the choices marked PROVISIONAL are the maintainer's to confirm)
- Date: 2026-12-24

## Context

`FR-DIST-001` lists the packages; `docs/12` WP-18 asks for a decision between `cargo-dist` and
`cargo-packager`. `FR-DIST-002` asks for a check for updates, which needs HTTPS and signatures. `ferrum`
on Linux x86_64 had about 54 KB left under its 6 MB (`docs/03`).

## Decision: packaging

`cargo xtask dist` packs with the tools of each system. Read on 2026-12-24:

| Candidate | Missing for `FR-DIST-001` |
|---|---|
| `cargo-dist` 0.34.0 | `.deb`, `.rpm`, AppImage, `.dmg` |
| `cargo-packager` 0.11.8 | `.rpm`; it brings its own updater format |

- Linux: `cargo-deb` 3.8.0 and `cargo-generate-rpm` 0.21.1 from the metadata in
  `crates/ferrum-app/Cargo.toml`. An AppImage is its runtime and a squashfs: `mksquashfs` makes it, and
  the runtime (release `20251108`) is pinned by SHA-256. Built on Debian 11 for glibc 2.31; the command
  refuses a program that needs a newer one.
- macOS: `iconutil`, `codesign` (ad hoc) and `hdiutil`.
- Windows: WiX **5.0.2** (PROVISIONAL). From version 6 on the project asks those who earn money with it
  for a maintenance fee; the maintainer decides whether a newer one is worth it. One `.msi` installs for
  the user or, with two properties, for everyone; *Add to PATH* is a feature that is off.

## Decision: the updater is `ferrum-update`

A second program of `ferrum-app`, started for a check and gone after it. Measured on macOS arm64
(optimized for size, fat LTO, stripped), added to an empty program:

| Dependencies | Added |
|---|---|
| `minisign-verify` 0.3.2 + `sha2` 0.11.3 | 33 KB |
| those + `ureq` 3.6.0 with its default `rustls` (aws-lc-rs, webpki-roots) | 1.66 MB |
| those + `ureq` + `rustls` 0.23.49 with `ring`, the system's certificates | 1.15 MB (chosen) |

- No option fits in 54 KB, so none is linked into `ferrum`. This also keeps the memory of HTTPS out of the
  processes that stay (`docs/03` §2).
- `webpki-roots` has a license that `deny.toml` does not allow; the system's certificates need no such list.
  `rustls` calls `ring` deprecated because it has no post-quantum key exchange; what is fetched is public,
  and the signature is what is trusted.

## Decision: how an update is made

1. A window gets the keyboard, a day has passed since the last check, and the setting allows it: `ferrum`
   starts `ferrum-update --check`. No timer runs (`NFR-PERF-06`). *Check now* starts it too, but the
   limit holds for it as well: within the day the helper makes no request and gives the last result and when
   the next check is possible, or that the other channel was the one looked at. The time of the last check is
   kept when the clock is set back, so a clock that is right again allows no second check. While the clock is
   more than a day behind that time, a day is counted from the first start that saw it, so the checks do not
   stop for good either (in the worst case, a clock just over a day behind, for two days). A clock set
   *forward* looks like time that passed, and allows one.
2. The helper notes the time **before** the request, so a failing server is not asked again that day. It
   reads `update.toml` and `update.toml.minisig` from the latest GitHub release, or for the beta channel
   from the release `channel-beta` (PROVISIONAL), which `release.yml` rewrites.
3. A version that is not newer, or a channel without any release, ends it, and drops a staged one that was
   withdrawn. So does a pre-release on the stable channel.
4. The payload is a `.tar.gz` for every system. Its size and SHA-256 are in the signed manifest. It is
   unpacked in the state directory, and its `ferrum --version` is run: a build that does not start here is
   never installed.
5. The next start hands over to the staged `ferrum-update --apply` (Unix: the
   same process). Every file is copied beside its target and flushed, then renamed, the program first. The
   mark of the update goes last, so a start after a crash finishes it. After a failure every file goes back,
   also those an earlier try replaced; if that fails too, the user is told, the mark stays and the next start
   tries again. `ferrum` itself is never moved aside in either direction, so there is always one to start, and
   the folders are flushed before the mark changes. Meanwhile the updater holds the lock `running` alone,
   which every `ferrum` shares while it runs: with one open the update waits. A start in between waits, 15 s
   at most, and then starts over as the version in place; when the time is up it goes on and tells the user.
   One that began before the update and looks after it finds in `update/installed` that it is the older one,
   and starts over too, once.
   The replaced files are kept in `update/previous` (R-12).

What comes from the network is hostile until the signature says otherwise: three hosts, HTTPS only, at most
three redirects, and limits on the size of the manifest, the download, the unpacked files and their number;
only plain files with plain names.

Several windows are one process: the update waits until the last one closes and Ferrum starts again. The
daemon keeps running with the sessions. It stays the old version until it ends, and the protocol's versions
decide whether the new UI can talk to it (`docs/06` §7).

A package updates itself only when it carries the file `ferrum-package` (`.tar.gz`, AppImage, `.dmg`,
`.zip`). `.deb`, `.rpm`, `.msi` (PROVISIONAL: Windows Installer counts as a package manager), AUR, winget,
Scoop, a Homebrew cask and a build from source are told about a version and left to what installed them.

## Decision: keys

`packaging/minisign.pub` holds the public key, made on 2026-12-24. While it is empty a build makes **no**
request and refuses updates, and `release.yml` refuses a tag. The secret key is in the environment `release`
of GitHub, which asks for the maintainer's approval: one job reads it, which runs only `minisign`, on files
whose hashes it checks. The key is ed25519 (`docs/10` §5), although `minisign` 2 makes another kind by default.
`docs/release/signing.md` says how the maintainer makes it.

## Decision: a fix of an older version

A tag such as v0.5.1 after v0.6.0 is published, and neither the latest release nor `channel-beta` changes: both
only go to a higher version. Users of 0.5.0 are offered 0.6.0, as before.

## Consequences

- The packages carry the licenses of the linked crates and of the code of others inside them (such as mimalloc),
  collected from their sources for each target.
- A Homebrew with a folder of its own is not recognized, so that cask updates itself, as the `.dmg` does.

- Each package has a third program; its size is in `PROGRESS.md`.
- A file that a later version no longer has stays in the folder (`shortcut:` in `update/apply.rs`).
- On macOS the signature of the application is that of the files, so replacing all of them keeps it valid.
