<p align="center"><img src="assets/brand/png/ferrum-icon-128.png" width="96" alt=""></p>
<h1 align="center">Ferrum</h1>
<p align="center">A terminal that groups your sessions by project, keeps them running when you close the window,
and stays small.</p>

![Ferrum with a project of two panes](docs/images/panes.png)

- **Projects, not loose tabs.** A project has one or more folders, its sessions, its panes and, if you
  want, the commands it starts with.
- **Sessions outlive the window.** They run in a background process. Close Ferrum, open it again, and they
  are as you left them.
- **Light.** One goal rules the design: under 50 MB for 10 sessions of 10 000 lines, window and background
  process together. Measured: 40.7 to 40.8 MB (2026-12-23, Apple M2, macOS, 1440 x 900 at scale 1); what was
  added since then has not been measured yet.
- **No graphics card needed.** Ferrum draws with the processor.
- **A complete terminal.** 24-bit color, ligatures, links, search with regular expressions, jumps between
  prompts, and images (kitty graphics, sixel, iTerm2).
- **Every command by keyboard, every option in the settings.** A command palette runs every command; no
  file has to be edited.
- **Private.** No telemetry. The one request Ferrum makes by itself asks GitHub, at most once a day, whether there
  is a new version; [one setting turns it off](docs/user/install.md#updates).

> **Very large windows may not fit under 50 MB.** The picture of a 3840 x 2160 window alone takes 33 MB,
> and the system can keep two. The [FAQ](docs/user/faq.md#memory-and-speed) has the numbers. The pictures here are
> of such a case: a debug build in a window of 2560 x 1520 pixels.

| Quick switch | Settings |
|---|---|
| ![The quick switch over a project](docs/images/quick-switch.png) | ![The appearance settings](docs/images/settings.png) |

## Status

Pre-alpha, for macOS, Linux and Windows. There is no release to download yet:
[build it from source](docs/user/install.md). The packages and the updater are written, and nothing has been
published with them. It is measured on macOS. On Linux and Windows the automatic
tests run, but most checks by a person are pending
([list](docs/manual-verification.md)).

## Documentation

- [User guide](docs/user/README.md): [install](docs/user/install.md),
  [quick start](docs/user/quick-start.md), [shortcuts](docs/user/shortcuts.md),
  [settings](docs/user/settings.md), [FAQ](docs/user/faq.md),
  [compatibility](docs/user/compat.md)
- [Contributing](CONTRIBUTING.md) and the [specification](docs/spec/README.md)
- [Changelog](CHANGELOG.md), [progress and measurements](PROGRESS.md), [security reports](SECURITY.md)

## License

[MIT](LICENSE-MIT) or [Apache-2.0](LICENSE-APACHE), at your option. Software, fonts and themes by others are
listed in [THIRD_PARTY.md](THIRD_PARTY.md).
