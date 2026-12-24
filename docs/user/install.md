# Installing and updating Ferrum

There is no release yet; this describes the first one.

## Install

A package manager is the simplest way, and it checks the files for you.

| System | With a package manager | From the page of releases |
|---|---|---|
| macOS 12 or newer | Homebrew cask | `.dmg` for your processor (`aarch64`: Apple silicon, `x86_64`: Intel) |
| Windows 10 1809 or newer | winget, Scoop | `.msi`, or `.zip` to use without installing |
| Linux, glibc 2.31 or newer | AUR | `.deb`, `.rpm`, `.AppImage`, or `.tar.gz` for any folder |

The `.msi` installs for you only. For everyone, as administrator:
`msiexec /i ferrum-VERSION-windows-x86_64.msi ALLUSERS=1 MSIINSTALLPERUSER=""`. *Add to PATH* is an option
of the installer, off at first.

## "Ferrum cannot be opened" and "Windows protected your PC"

Ferrum is not signed with a paid Apple or Microsoft certificate yet, so both systems warn about it.
Check the file first (below). Then:

- **macOS**: right-click *Ferrum* in Applications and choose *Open*. If that is not offered, open
  *System Settings → Privacy & Security* and choose *Open Anyway*, or run
  `xattr -d com.apple.quarantine /Applications/Ferrum.app`.
- **Windows**: *More info*, then *Run anyway*.

## Check a download

Each release has `SHA256SUMS`. In the folder of the download:

```bash
sha256sum --ignore-missing -c SHA256SUMS         # Linux
shasum -a 256 --ignore-missing -c SHA256SUMS     # macOS
```

```powershell
Get-FileHash ferrum-VERSION-windows-x86_64.msi   # Windows: compare with the line in SHA256SUMS
```

Every file also has a signature, `FILE.minisig`, for the key in `packaging/minisign.pub`:
`minisign -Vm FILE -P KEY`.

## Updates

Once a day at most, Ferrum asks GitHub whether there is a new version, downloads it and checks its
signature. The status bar says when it is ready. It is used the next time Ferrum starts, once all its windows
were closed. Your sessions keep running meanwhile; the daemon that holds them stays the old version until it
ends.

- **What is sent**: the request itself, with the version of Ferrum and your system and processor type. No
  name, no identifier, nothing about your use. It is the only time Ferrum uses the network by itself.
- **Turn it off**: Settings → Updates → *Check automatically*. *Check now* works either way, but
  Ferrum asks at most once a day: sooner, it shows the last result and when the next check is possible.
- **Beta** also offers versions that are not finished.
- **Installed by a package manager** (`.deb`, `.rpm`, `.msi`, AUR, Homebrew, Scoop, winget): Ferrum only tells
  you that there is a new version. Update it the way you installed it.
- **Going back**: the files of the version before are in the folder `update/previous` of Ferrum's state
  directory. Close Ferrum, copy them over the new ones, and turn off the check.

## Uninstall

Remove it the way you installed it. Your settings and projects stay; delete Ferrum's configuration, data and
state folders to remove them too.
