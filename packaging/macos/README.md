# packaging/macos

`Info.plist` and the entitlements (none) of `Ferrum.app`; `cargo xtask dist` makes it and its `.dmg`, one per
architecture (Q-03). Signing: `docs/release/signing.md`.

`LSEnvironment` sets what `ferrum` otherwise restarts itself for (ADR 0031): started from Finder or the Dock, it does not. The
start that follows an update still does.
