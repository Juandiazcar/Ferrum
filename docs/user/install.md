# Install

There is no finished version yet, only release candidates of 1.0, to try. Download one from
[Releases](https://github.com/Juandiazcar/ferrum/releases) (what each file is, is
[below](#the-packages-of-a-release)), or build Ferrum from source.

## Build

You need:

- [Git](https://git-scm.com) and [Rust through `rustup`](https://rustup.rs). The repository names the
  toolchain it uses, and `rustup` installs it by itself.
- A C compiler, for the compression and encryption libraries: Xcode Command Line Tools on macOS
  (`xcode-select --install`), GCC or Clang on Linux, the Visual Studio C++ build tools on Windows.

```bash
git clone https://github.com/Juandiazcar/Ferrum.git
cd Ferrum
cargo build --release --locked -p ferrum-app -p ferrum-daemon
```

This writes three programs to `target/release`: `ferrum`, the window; `ferrumd`, the background process that
runs your sessions; and `ferrum-update`, which looks for new versions. **Keep them in the same folder**,
wherever you put them. Then start `ferrum`:

```bash
target/release/ferrum
```

On Linux, X11 needs a few libraries that most desktops already have. On Debian and Ubuntu:

```bash
sudo apt install libxkbcommon-x11-0 libxcursor1 libxrandr2 libxi6 libx11-xcb1
```

## Supported systems

| System | State |
|---|---|
| macOS 12 or later | where Ferrum is measured |
| Linux (X11, Wayland) | has automatic tests; most checks by a person on a real desktop are pending |
| Windows 10 (1809 or later), Windows 11 | the same as Linux |

What a person has not checked yet, on macOS too, is listed in
[manual-verification.md](../manual-verification.md). Differences between systems are in
[Compatibility](compat.md#differences-between-systems).

## Where Ferrum keeps its files

| | Linux | macOS | Windows |
|---|---|---|---|
| Settings, shortcuts, themes | `~/.config/ferrum` | `~/Library/Application Support/ferrum` | `%APPDATA%\ferrum` |
| Projects | `~/.local/share/ferrum` | the same | `%APPDATA%\ferrum` |
| Window state, logs, updates | `~/.local/state/ferrum` | the same | `%LOCALAPPDATA%\ferrum` |
| While it runs | `$XDG_RUNTIME_DIR/ferrum`, else `/tmp/ferrum-<uid>` | `$TMPDIR/ferrum` | `%LOCALAPPDATA%\ferrum\run` |

**Portable mode**: put an empty file called `ferrum-portable` beside the programs. Everything then
goes to `config`, `data`, `state` and `run` folders beside them.

**Another folder**: the variables `FERRUM_CONFIG_DIR`, `FERRUM_DATA_DIR`, `FERRUM_STATE_DIR` and
`FERRUM_RUNTIME_DIR` each replace one row of the table.

## Updates

**A build from source** does not update itself. Pull the changes, build again and start `ferrum`.

**The background process of the old version goes on** while it has sessions, after any kind of update. To
change it too, run *Restart daemon* from the command palette (`Ctrl+Shift+P` / `Cmd+Shift+P`): **this ends
the programs in your sessions**; projects, panes and folders come back with new shells.

### The check for new versions

At most once in 24 hours, when a window gets the keyboard, Ferrum asks GitHub whether there is a new version.

- **What is sent**: a request with the version of Ferrum, your system and your processor type. No name, no
  identifier, nothing about your use. It is the only time Ferrum uses the network by itself.
- **Turn it off**: Settings → Updates → *Check automatically*.
- ***Check now*** works either way, but within the same 24 hours: sooner, it makes no request and shows the last
  result and when the next check is possible. A check that failed counts too.
- **Channel**: *Stable*, or *Beta*, which also offers versions that are not finished.
- **Until 1.0.0** the channel *Stable* has nothing to find: *Check now* says that yours is the newest version.
  Release candidates are in *Beta*.

### What happens with a new version

| Installed with | What Ferrum does |
|---|---|
| `.dmg`, `.zip`, `.AppImage`, `.tar.gz` | downloads it, checks the maintainer's signature, tries that it runs, and says *Ferrum ... is ready*. It is used the next time Ferrum starts, once all its windows were closed |
| a package manager, `.deb`, `.rpm`, `.msi`, or built from source | only says *Ferrum ... is available*: update it the way you installed it |

It also only tells you when it cannot write to its own folder. After an update Ferrum says *Ferrum was updated
to ...*. Your sessions keep running meanwhile.

**If an update fails**, Ferrum puts the files of the version before back, starts with them and says so. If it says that
the update *stopped halfway*, close Ferrum and start it again: it tries once more. If that stays, install Ferrum again.

**To go back yourself**: the files that the last update replaced are in `update/previous`, in the
[window state folder](#where-ferrum-keeps-its-files). Turn off *Check automatically*, close Ferrum, and copy them
over the new ones.

## Remove

Close the last window with *End sessions*, then delete the programs, or remove the package the way you installed
it. Your settings and projects stay until you delete the folders above.

## The packages of a release

The files are in [Releases](https://github.com/Juandiazcar/ferrum/releases). **The package managers do not have
Ferrum yet.** Only the `.dmg` has been opened by a person, on one Mac.

| System | With a package manager | As a file |
|---|---|---|
| macOS 12 or later | Homebrew cask | `.dmg` for your processor: `aarch64` (Apple silicon) or `x86_64` (Intel) |
| Windows 10 (1809 or later) | winget, Scoop | `.msi`, or `.zip` to use without installing |
| Linux, glibc 2.31 or later | AUR | `.deb`, `.rpm`, `.AppImage`, or `.tar.gz` for any folder |

- **The `.msi`** installs for you only. For everyone, as administrator:
  `msiexec /i ferrum-VERSION-windows-x86_64.msi ALLUSERS=1 MSIINSTALLPERUSER=""`. *Add to PATH* is an option of
  the installer, off at first.
- **On Linux** the packages also bring the [`xterm-ferrum`](compat.md#the-xterm-ferrum-entry) entry.

### Warnings about an unknown developer

Ferrum is not signed with a paid Apple or Microsoft certificate, so both systems warn about it. Check the file
first (below). Then:

- **macOS**: open *System Settings → Privacy & Security* and choose *Open Anyway*, or run
  `xattr -d com.apple.quarantine /Applications/Ferrum.app`.
- **Windows**: *More info*, then *Run anyway*.

### Check a download

Each release has a file `SHA256SUMS`. In the folder of the download:

```bash
sha256sum --ignore-missing -c SHA256SUMS         # Linux
shasum -a 256 --ignore-missing -c SHA256SUMS     # macOS
```

```powershell
Get-FileHash ferrum-VERSION-windows-x86_64.msi   # Windows: compare with the line in SHA256SUMS
```

Every file also has a signature, `FILE.minisig`, by the key in
[`packaging/minisign.pub`](../../packaging/minisign.pub): `minisign -Vm FILE -p minisign.pub`.
